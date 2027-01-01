// SPDX-License-Identifier: Apache-2.0

//! Measured ears from SOFA files (AES69, the *Spatially Oriented Format for
//! Acoustics*): impulse responses from many directions to both ears.

use super::hdf5::{Dataset, Hdf5Error, Hdf5File};
use super::vector::{cross, dot, length, scaled, sub, unit, Vector};

/// Why a file can't be used, in words for a person.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SofaError {
    #[error(transparent)]
    File(#[from] Hdf5Error),
    #[error("this isn't a SOFA file: {0}")]
    NotSofa(&'static str),
    #[error("Audio Ninja can't use this kind of SOFA file: {0}")]
    Unsupported(String),
    #[error("this file has no usable ears in it: {0}")]
    Unusable(&'static str),
}

use SofaError::{NotSofa, Unsupported, Unusable};

type Result<T> = std::result::Result<T, SofaError>;

/// Most measurements in one file.
const MAX_MEASUREMENTS: usize = 100_000;

/// What a file holds, as it was measured.
pub struct Sofa {
    pub name: String,
    pub license: String,
    pub sample_rate: f32,
    /// Where the sound came from in each measurement, seen from the head
    /// (front, left, up), in metres.
    pub sources: Vec<Vector>,
    /// Samples of one response.
    pub samples: usize,
    /// `samples` for the left ear and then the right, for each measurement.
    responses: Vec<f32>,
    /// What comes before the first sample, in samples: one for each ear, of
    /// all measurements or of each.
    delays: Vec<f32>,
}

impl Sofa {
    /// Read a file.
    pub fn read(file: &[u8]) -> Result<Self> {
        let file = Hdf5File::open(file)?;
        let field = |name: &str| file.text(name).map(tidy).unwrap_or_default();
        if file.text("Conventions") != Some("SOFA") {
            return Err(NotSofa("it doesn't say that it is one"));
        }
        let conventions = field("SOFAConventions");
        let kind = field("DataType");
        // FIRE is the older name of FIR-E.
        if !matches!(kind.as_str(), "FIR" | "FIR-E" | "FIRE") {
            return Err(Unsupported(format!(
                "it has {} data, and only impulse responses (FIR) work",
                if kind.is_empty() { "unnamed" } else { &kind }
            )));
        }
        let missing = NotSofa("it has no impulse responses");
        let ir = file.dataset("Data.IR")?.ok_or(missing.clone())?;
        // FIR-E has an emitter between the ears and the samples, or after them.
        let (m, r, samples) = match *ir.dims() {
            [m, r, n] => (m, r, n),
            [m, r, 1, n] | [m, r, n, 1] => (m, r, n),
            _ => {
                return Err(Unsupported(
                    "it was measured with several speakers at a time".into(),
                ))
            }
        };
        if r != 2 {
            return Err(Unsupported(format!(
                "it has {r} microphones, and ears are two"
            )));
        }
        if m == 0 || samples < 16 {
            return Err(missing);
        }
        if m > MAX_MEASUREMENTS {
            return Err(Hdf5Error::TooLarge("it has too many directions").into());
        }

        let read = |name: &str| -> Result<Option<Table>> {
            let Some(d) = file.dataset(name)? else {
                return Ok(None);
            };
            Table::read(&file, &d).map(Some)
        };
        let rate = read("Data.SamplingRate")?
            .and_then(|t| t.values.first().copied())
            .filter(|r| (16_000.0..=400_000.0).contains(r))
            .ok_or(Unusable("its sample rate is missing or unusual"))?;
        let delays = match read("Data.Delay")? {
            Some(t) if t.values.iter().any(|v| !v.is_finite()) => {
                return Err(Unusable("its delays make no sense"))
            }
            Some(t) if t.values.len() == 2 || t.values.len() == 2 * m => t.values,
            _ => vec![0.0; 2],
        };

        let places = |name| -> Result<Places> {
            Ok(match read(name)? {
                Some(t) => t.places()?,
                None => Places::default(),
            })
        };
        let sources = read("SourcePosition")?
            .ok_or(NotSofa("it doesn't say where the sound came from"))?
            .places()?;
        let listener = places("ListenerPosition")?;
        let view = places("ListenerView")?;
        let up = places("ListenerUp")?;
        let sources: Vec<Vector> = (0..m)
            .map(|i| {
                let from = sub(
                    sources.at(i).unwrap_or_default(),
                    listener.at(i).unwrap_or_default(),
                );
                seen_from(from, view.at(i), up.at(i))
            })
            .collect();
        let fine = |v: &Vector| length(*v).is_finite() && length(*v) > 0.01;
        if !sources.iter().all(fine) {
            return Err(Unusable("its directions make no sense"));
        }

        let mut responses = file.numbers(&ir)?;
        if responses.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
            return Err(Unusable("its impulse responses make no sense"));
        }
        let mut delays = delays;
        // The first microphone is the left ear unless the file says otherwise.
        let ears = places("ReceiverPosition")?;
        if let (Some(first), Some(second)) = (ears.at(0), ears.at(1)) {
            if first[1] < 0.0 && second[1] > 0.0 {
                for both in responses.chunks_exact_mut(2 * samples) {
                    let (a, b) = both.split_at_mut(samples);
                    a.swap_with_slice(b);
                }
                delays
                    .as_chunks_mut()
                    .0
                    .iter_mut()
                    .for_each(|[a, b]| std::mem::swap(a, b));
            }
        }

        Ok(Self {
            name: name(&field),
            license: field("License"),
            sample_rate: rate,
            sources,
            samples,
            responses,
            delays,
        })
        .inspect(|s| tracing::debug!("SOFA file: {conventions}, {m} directions of {}", s.name))
    }

    /// The response of an ear (0 left, 1 right) and the samples before it.
    pub fn response(&self, measurement: usize, ear: usize) -> (&[f32], f32) {
        let at = (2 * measurement + ear) * self.samples;
        let delay = self.delays.get(2 * measurement + ear);
        (
            &self.responses[at..at + self.samples],
            *delay.unwrap_or(&self.delays[ear]),
        )
    }
}

/// A small array of positions or the like.
struct Table {
    dims: Vec<usize>,
    values: Vec<f32>,
    /// Azimuth, elevation and distance, not x, y and z.
    spherical: bool,
}

impl Table {
    fn read(file: &Hdf5File, d: &Dataset) -> Result<Self> {
        Ok(Self {
            dims: d.dims().to_vec(),
            values: file.numbers(d)?,
            spherical: d
                .text("Type")
                .is_some_and(|t| t.to_ascii_lowercase().contains("spherical")),
        })
    }

    /// One position for each measurement (or ear), or one for all.
    fn places(self) -> Result<Places> {
        let fine = match *self.dims {
            [_, 3] | [_, 3, 1] => true,
            // A position for each measurement: take the first.
            [n, 3, each] if n > 0 && each > 0 => {
                let first = self.values.iter().step_by(each).copied().collect();
                return Table {
                    dims: vec![n, 3],
                    values: first,
                    ..self
                }
                .places();
            }
            _ => false,
        };
        if !fine {
            return Err(NotSofa("its positions don't have three numbers"));
        }
        let at = |p: &[f32; 3]| {
            if self.spherical {
                scaled(towards(p[0], p[1]), p[2])
            } else {
                [p[0], p[1], p[2]]
            }
        };
        Ok(Places(self.values.as_chunks().0.iter().map(at).collect()))
    }
}

/// Positions of each measurement, or one that holds for all.
#[derive(Default)]
struct Places(Vec<Vector>);

impl Places {
    fn at(&self, measurement: usize) -> Option<Vector> {
        self.0
            .get(measurement)
            .or(self.0.first().filter(|_| self.0.len() == 1))
            .copied()
    }
}

/// The direction at `azimuth` degrees to the left and `elevation` up.
pub fn towards(azimuth: f32, elevation: f32) -> Vector {
    let (az, el) = (azimuth.to_radians(), elevation.to_radians());
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}

/// `place` as seen by a head that looks along `view`, with `up` up. Without
/// a view that makes sense, it looks along the first axis.
fn seen_from(place: Vector, view: Option<Vector>, up: Option<Vector>) -> Vector {
    let front = view.and_then(unit).unwrap_or([1.0, 0.0, 0.0]);
    let up = up.and_then(unit).unwrap_or([0.0, 0.0, 1.0]);
    match unit(cross(up, front)) {
        Some(left) => [
            dot(place, front),
            dot(place, left),
            dot(place, cross(front, left)),
        ],
        None => place,
    }
}

/// Text from a file, fit to be shown: one line, not too long.
fn tidy(raw: &str) -> String {
    let words: Vec<&str> = raw
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ").chars().take(120).collect()
}

/// What to call the ears: the database and whose they are.
fn name(field: &impl Fn(&str) -> String) -> String {
    let database = ["DatabaseName", "Title"]
        .into_iter()
        .map(field)
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let whose = field("ListenerShortName");
    match (database.is_empty(), whose.is_empty()) {
        (false, false) if !database.contains(&whose) => format!("{database}, {whose}"),
        (true, _) => whose,
        _ => database,
    }
}
