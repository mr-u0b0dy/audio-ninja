// SPDX-License-Identifier: Apache-2.0

//! Calibration results as configuration files for CamillaDSP and BruteFIR.
//!
//! Only the file formats are used, as their documentation describes them. No code
//! of either program is here, and neither is run or linked.

use crate::calibration::CalibrationSolution;

#[derive(Clone, Debug, PartialEq)]
pub struct CamillaDspConfig {
    pub devices: DeviceConfig,
    pub filters: Vec<FilterConfig>,
    pub mixers: Vec<MixerConfig>,
    pub pipeline: Vec<PipelineStep>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceConfig {
    pub sample_rate: u32,
    pub chunk_size: u32,
    pub channels: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilterConfig {
    pub name: String,
    pub filter_type: FilterType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilterType {
    Biquad { coeffs: Vec<f32> },
    Conv { filename: String },
    Delay { delay_samples: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MixerConfig {
    pub name: String,
    pub channels_in: u32,
    pub channels_out: u32,
    pub mapping: Vec<Vec<f32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipelineStep {
    pub filter_name: String,
    pub channel: Option<u32>,
}

impl CamillaDspConfig {
    pub fn to_yaml(&self) -> String {
        let mut yaml = String::new();

        yaml.push_str("devices:\n");
        yaml.push_str(&format!("  samplerate: {}\n", self.devices.sample_rate));
        yaml.push_str(&format!("  chunksize: {}\n", self.devices.chunk_size));
        yaml.push_str(&format!("  channels: {}\n\n", self.devices.channels));

        if !self.filters.is_empty() {
            yaml.push_str("filters:\n");
            for filter in &self.filters {
                yaml.push_str(&format!("  {}:\n", filter.name));
                match &filter.filter_type {
                    FilterType::Biquad { coeffs } => {
                        yaml.push_str("    type: Biquad\n");
                        yaml.push_str("    parameters:\n");
                        if coeffs.len() >= 5 {
                            yaml.push_str(&format!("      b0: {}\n", coeffs[0]));
                            yaml.push_str(&format!("      b1: {}\n", coeffs[1]));
                            yaml.push_str(&format!("      b2: {}\n", coeffs[2]));
                            yaml.push_str(&format!("      a1: {}\n", coeffs[3]));
                            yaml.push_str(&format!("      a2: {}\n", coeffs[4]));
                        }
                    }
                    FilterType::Conv { filename } => {
                        yaml.push_str("    type: Conv\n");
                        yaml.push_str("    parameters:\n");
                        yaml.push_str(&format!("      filename: {}\n", filename));
                    }
                    FilterType::Delay { delay_samples } => {
                        yaml.push_str("    type: Delay\n");
                        yaml.push_str("    parameters:\n");
                        yaml.push_str(&format!("      delay: {}\n", delay_samples));
                    }
                }
            }
            yaml.push('\n');
        }

        if !self.pipeline.is_empty() {
            yaml.push_str("pipeline:\n");
            for step in &self.pipeline {
                yaml.push_str("  - type: Filter\n");
                if let Some(ch) = step.channel {
                    yaml.push_str(&format!("    channel: {}\n", ch));
                }
                yaml.push_str("    names:\n");
                yaml.push_str(&format!("      - {}\n", step.filter_name));
            }
        }

        yaml
    }
}

pub fn solution_to_camilladsp(
    solution: &CalibrationSolution,
    sample_rate: u32,
    channels: u32,
) -> CamillaDspConfig {
    let mut filters = Vec::new();
    let mut pipeline = Vec::new();

    // Add delay filters
    for (idx, delay) in solution.delays.iter().enumerate() {
        let delay_samples = (delay.as_secs_f32() * sample_rate as f32) as u32;
        if delay_samples > 0 {
            let filter_name = format!("delay_ch{}", idx);
            filters.push(FilterConfig {
                name: filter_name.clone(),
                filter_type: FilterType::Delay { delay_samples },
            });
            pipeline.push(PipelineStep {
                filter_name,
                channel: Some(idx as u32),
            });
        }
    }

    // Add PEQ filters
    for (idx, biquad) in solution.peq.iter().enumerate() {
        let filter_name = format!("peq{}", idx);
        filters.push(FilterConfig {
            name: filter_name.clone(),
            filter_type: FilterType::Biquad {
                coeffs: vec![
                    biquad.coeffs.b0,
                    biquad.coeffs.b1,
                    biquad.coeffs.b2,
                    biquad.coeffs.a1,
                    biquad.coeffs.a2,
                ],
            },
        });
        pipeline.push(PipelineStep {
            filter_name,
            channel: None, // Apply to all channels
        });
    }

    // Add FIR convolution if present
    if let Some(_fir) = &solution.fir {
        filters.push(FilterConfig {
            name: "fir_correction".into(),
            filter_type: FilterType::Conv {
                filename: "fir_coeffs.wav".into(),
            },
        });
        pipeline.push(PipelineStep {
            filter_name: "fir_correction".into(),
            channel: None,
        });
    }

    CamillaDspConfig {
        devices: DeviceConfig {
            sample_rate,
            chunk_size: 1024,
            channels,
        },
        filters,
        mixers: vec![],
        pipeline,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BruteFirConfig {
    pub sample_rate: u32,
    pub filter_length: u32,
    pub partitions: u32,
    pub coeffs: Vec<Vec<f32>>,
}

impl BruteFirConfig {
    pub fn to_config_file(&self) -> String {
        let mut config = String::new();

        config.push_str(&format!("sampling_rate: {};\n", self.sample_rate));
        config.push_str(&format!("filter_length: {};\n", self.filter_length));
        config.push_str(&format!("partitions: {};\n", self.partitions));
        config.push_str("float_bits: 32;\n\n");

        for (idx, _coeffs) in self.coeffs.iter().enumerate() {
            config.push_str(&format!("coeff \"ch{}\" {{\n", idx));
            config.push_str("  format: \"FLOAT_LE\";\n");
            config.push_str(&format!("  filename: \"ch{}_coeffs.raw\";\n", idx));
            config.push_str("};\n\n");
        }

        config
    }
}

pub fn solution_to_brutefir(solution: &CalibrationSolution, sample_rate: u32) -> BruteFirConfig {
    let coeffs = if let Some(fir) = &solution.fir {
        vec![fir.taps.clone()]
    } else {
        vec![vec![1.0]] // Impulse
    };

    let filter_length = coeffs.first().map(|c| c.len()).unwrap_or(1) as u32;
    let partitions = (filter_length / 512).max(1);

    BruteFirConfig {
        sample_rate,
        filter_length,
        partitions,
        coeffs,
    }
}

/// A CamillaDSP (3.x and 4.x syntax) configuration that applies the routes' trim, delay
/// and EQ to `sink_id`'s channels, so a calibration can be used with
/// CamillaDSP instead of the engine.
///
/// It reads from stdin and writes to stdout: set the capture and playback
/// devices to the ones CamillaDSP should use.
pub fn routes_to_camilladsp(
    routes: &[crate::router::Route],
    sink_id: &str,
    channels: usize,
    sample_rate: u32,
) -> String {
    let name = |speaker: &str| -> String {
        speaker
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    let mut y = String::new();
    y.push_str(&format!(
        "# Room correction for {sink_id}, generated by Audio Ninja.\n\
         # Set the capture and playback devices to the ones CamillaDSP should use.\n\
         devices:\n  samplerate: {sample_rate}\n  chunksize: 1024\n\
         \x20 capture:\n    type: Stdin\n    channels: {channels}\n    format: F32_LE\n\
         \x20 playback:\n    type: Stdout\n    channels: {channels}\n    format: F32_LE\n"
    ));

    let mut filters = String::new();
    let mut pipeline = String::new();
    let mut sorted: Vec<&crate::router::Route> =
        routes.iter().filter(|r| r.sink_id == sink_id).collect();
    sorted.sort_by_key(|r| r.channel);
    for r in sorted {
        let base = name(&r.speaker_id);
        let mut names = Vec::new();
        for (i, band) in r.peq.iter().enumerate() {
            let n = format!("{base}_eq{}", i + 1);
            filters.push_str(&format!(
                "  {n}:\n    type: Biquad\n    parameters:\n      type: Peaking\n      \
                 freq: {}\n      gain: {}\n      q: {}\n",
                band.freq_hz, band.gain_db, band.q
            ));
            names.push(n);
        }
        if r.trim_db != 0.0 {
            let n = format!("{base}_trim");
            filters.push_str(&format!(
                "  {n}:\n    type: Gain\n    parameters:\n      gain: {}\n      scale: dB\n",
                r.trim_db
            ));
            names.push(n);
        }
        if r.delay_ms != 0.0 {
            let n = format!("{base}_delay");
            filters.push_str(&format!(
                "  {n}:\n    type: Delay\n    parameters:\n      delay: {}\n      unit: ms\n      \
                 subsample: true\n",
                r.delay_ms
            ));
            names.push(n);
        }
        if names.is_empty() {
            continue;
        }
        pipeline.push_str(&format!(
            "  - type: Filter\n    description: {}\n    channels: [{}]\n    names:\n",
            r.speaker_id, r.channel
        ));
        for n in names {
            pipeline.push_str(&format!("      - {n}\n"));
        }
    }
    if !filters.is_empty() {
        y.push_str("\nfilters:\n");
        y.push_str(&filters);
        y.push_str("\npipeline:\n");
        y.push_str(&pipeline);
    }
    y
}
