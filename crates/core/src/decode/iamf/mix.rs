// SPDX-License-Identifier: Apache-2.0

//! What the descriptors say and libiamf does not report: the names and
//! loudness of the mix presentations (IAMF v1.1.0 section 3.7).

use super::{leb128, BINAURAL, OBU_AUDIO_ELEMENT, OBU_MIX_PRESENTATION};
use crate::decode::MixName;

/// `layout_type` values.
const LAYOUT_SOUND_SYSTEM: u8 = 2;
const LAYOUT_BINAURAL: u8 = 3;

/// What a mix was measured on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MeasuredOn {
    /// IAMF `sound_system` value.
    Speakers(u8),
    Headphones,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mix {
    pub id: u32,
    pub names: Vec<MixName>,
    /// Audio elements of all its sub-mixes.
    pub elements: Vec<u32>,
    /// Integrated loudness (LKFS) per layout. Empty for a mix of several
    /// sub-mixes, which are measured one by one.
    pub loudness: Vec<(MeasuredOn, f32)>,
}

impl Mix {
    /// Integrated loudness when played on `on`; if the stream does not have
    /// it, that of the largest layout it was measured on. `None` for values
    /// that cannot be a programme's loudness (0 is what encoders write when
    /// they did not measure).
    pub fn loudness_on(&self, on: MeasuredOn, channels: impl Fn(u8) -> usize) -> Option<f32> {
        let exact = self.loudness.iter().find(|(l, _)| *l == on);
        let largest = || {
            self.loudness.iter().max_by_key(|(l, _)| match l {
                MeasuredOn::Speakers(s) => channels(*s),
                MeasuredOn::Headphones => 0,
            })
        };
        let (_, lkfs) = exact.or_else(largest)?;
        (*lkfs > -70.0 && *lkfs < 0.0).then_some(*lkfs)
    }
}

/// Reads fields one after another; `None` past the end.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn q7_8(&mut self) -> Option<f32> {
        let b = self.take(2)?;
        Some(f32::from(i16::from_be_bytes([b[0], b[1]])) / 256.0)
    }

    fn leb(&mut self) -> Option<u32> {
        let (value, n) = leb128(self.0)?;
        self.take(n)?;
        u32::try_from(value).ok()
    }

    fn string(&mut self) -> Option<String> {
        let end = self.0.iter().take(128).position(|b| *b == 0)?;
        let text = String::from_utf8_lossy(self.take(end)?).into_owned();
        self.take(1)?;
        Some(text)
    }

    /// A mix gain parameter definition.
    fn skip_mix_gain(&mut self) -> Option<()> {
        self.leb()?; // parameter_id
        self.leb()?; // parameter_rate
        if self.u8()? & 0x80 == 0 {
            self.leb()?; // duration
            if self.leb()? == 0 {
                for _ in 0..self.leb()? {
                    self.leb()?;
                }
            }
        }
        self.take(2).map(|_| ())
    }

    fn loudness(&mut self) -> Option<(MeasuredOn, f32)> {
        let layout = self.u8()?;
        let on = match layout >> 6 {
            LAYOUT_SOUND_SYSTEM => MeasuredOn::Speakers(layout >> 2 & 0x0f),
            LAYOUT_BINAURAL => MeasuredOn::Headphones,
            _ => return None,
        };
        let info = self.u8()?;
        let integrated = self.q7_8()?;
        self.take(2)?; // digital_peak
        if info & 1 != 0 {
            self.take(2)?; // true_peak
        }
        if info & 2 != 0 {
            let anchors = self.u8()?;
            self.take(3 * usize::from(anchors))?;
        }
        if info & !3 != 0 {
            let size = self.leb()?;
            self.take(size as usize)?;
        }
        Some((on, integrated))
    }
}

fn mix(body: &[u8]) -> Option<Mix> {
    let mut f = Fields(body);
    let id = f.leb()?;
    let labels = f.leb()?;
    let languages = (0..labels)
        .map(|_| f.string())
        .collect::<Option<Vec<_>>>()?;
    let names = languages
        .into_iter()
        .map(|language| {
            Some(MixName {
                language,
                name: f.string()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let sub_mixes = f.leb()?;
    let mut elements = Vec::new();
    let mut loudness = Vec::new();
    for _ in 0..sub_mixes {
        for _ in 0..f.leb()? {
            elements.push(f.leb()?);
            for _ in 0..labels {
                f.string()?;
            }
            f.u8()?; // headphones_rendering_mode and flags
            let extension = f.leb()?;
            f.take(extension as usize)?;
            f.skip_mix_gain()?;
        }
        f.skip_mix_gain()?;
        for _ in 0..f.leb()? {
            loudness.push(f.loudness()?);
        }
    }
    if sub_mixes != 1 {
        loudness.clear();
    }
    Some(Mix {
        id,
        names,
        elements,
        loudness,
    })
}

/// The OBUs in `descriptors`: type and where the payload is, after any
/// extension header.
fn obus(descriptors: &[u8]) -> Vec<(u8, std::ops::Range<usize>)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(&h) = descriptors.get(at) {
        let Some((size, n)) = leb128(&descriptors[at + 1..]) else {
            break;
        };
        let start = at + 1 + n;
        let Some(end) = usize::try_from(size)
            .ok()
            .and_then(|size| start.checked_add(size))
            .filter(|end| *end <= descriptors.len())
        else {
            break;
        };
        let extension = if h & 0x01 != 0 {
            leb128(&descriptors[start..end]).map(|(len, n)| (len as usize).saturating_add(n))
        } else {
            Some(0)
        };
        if let Some(body) = extension
            .and_then(|e| start.checked_add(e))
            .filter(|body| *body <= end)
        {
            found.push((h >> 3, body..end));
        }
        at = end;
    }
    found
}

/// The mixes in the descriptors, in stream order. One that cannot be read is
/// left out: it still plays, without its name and loudness.
pub(super) fn mixes(descriptors: &[u8]) -> Vec<Mix> {
    obus(descriptors)
        .into_iter()
        .filter(|(kind, _)| *kind == OBU_MIX_PRESENTATION)
        .filter_map(|(_, body)| mix(&descriptors[body]))
        .collect()
}

/// The descriptors with binaural channel elements declared as stereo, which
/// is how they are coded. libiamf 2.0.1 has no channel order for the
/// binaural layout: it plays the right channel on the left and nothing on
/// the right.
pub(super) fn binaural_as_stereo(descriptors: &[u8]) -> Vec<u8> {
    let mut out = descriptors.to_vec();
    for (kind, body) in obus(descriptors) {
        if kind != OBU_AUDIO_ELEMENT {
            continue;
        }
        if let Some(layer) =
            first_layer(&descriptors[body.clone()]).and_then(|at| out.get_mut(body.start + at))
        {
            if i32::from(*layer >> 4) == BINAURAL {
                *layer = STEREO << 4 | (*layer & 0x0f);
            }
        }
    }
    out
}

/// Whether audio element `id` is a binaural recording.
pub(super) fn is_binaural(descriptors: &[u8], id: u32) -> bool {
    obus(descriptors)
        .into_iter()
        .filter(|(kind, _)| *kind == OBU_AUDIO_ELEMENT)
        .map(|(_, body)| &descriptors[body])
        .filter(|body| Fields(body).leb() == Some(id))
        .any(|body| {
            first_layer(body)
                .and_then(|at| body.get(at))
                .is_some_and(|layer| i32::from(layer >> 4) == BINAURAL)
        })
}

/// `loudspeaker_layout` for stereo.
const STEREO: u8 = 1;

/// Where the first channel layer's configuration starts in an Audio Element
/// OBU; `None` unless the element is channel-based.
fn first_layer(body: &[u8]) -> Option<usize> {
    let mut f = Fields(body);
    f.leb()?; // audio_element_id
    if f.u8()? >> 5 != 0 {
        return None;
    }
    f.leb()?; // codec_config_id
    for _ in 0..f.leb()? {
        f.leb()?; // audio_substream_id
    }
    if f.leb()? != 0 {
        // Demixing and recon gain parameters go with scalable layers, which
        // a binaural element cannot have.
        return None;
    }
    f.u8()?; // num_layers
    Some(body.len() - f.0.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_off_or_odd_descriptors_are_left_alone() {
        // A mix that says it has a name but ends, an OBU longer than the
        // data, and an empty extension header.
        for data in [
            &[OBU_MIX_PRESENTATION << 3, 3, 1, 1, b'e'][..],
            &[OBU_AUDIO_ELEMENT << 3, 200, 1, 0],
            &[OBU_AUDIO_ELEMENT << 3 | 1, 0],
            &[OBU_AUDIO_ELEMENT << 3, 0x80],
            &[],
        ] {
            assert_eq!(mixes(data), []);
            assert_eq!(binaural_as_stereo(data), data);
        }
    }

    #[test]
    fn loudness_that_was_not_measured_is_not_used() {
        let mix = |loudness| Mix {
            id: 1,
            names: Vec::new(),
            elements: vec![1],
            loudness,
        };
        let channels = |s: u8| usize::from(s) * 2 + 2;
        let on = MeasuredOn::Speakers(3);
        let stereo = MeasuredOn::Speakers(0);
        assert_eq!(mix(vec![(stereo, 0.0)]).loudness_on(on, channels), None);
        assert_eq!(mix(vec![(stereo, -99.0)]).loudness_on(on, channels), None);
        assert_eq!(mix(vec![]).loudness_on(on, channels), None);
        // The layout itself, else the largest there is.
        let m = mix(vec![(stereo, -20.0), (MeasuredOn::Speakers(1), -18.0)]);
        assert_eq!(m.loudness_on(stereo, channels), Some(-20.0));
        assert_eq!(m.loudness_on(on, channels), Some(-18.0));
    }
}
