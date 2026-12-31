// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja calibration …`: measure the room through the daemon.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};
use serde_json::{json, Value};

use crate::ApiClient;

const POLL: Duration = Duration::from_millis(250);

#[derive(Subcommand, Debug)]
pub(crate) enum CalibrationCommands {
    /// Measure every speaker with a microphone at the listening position
    Start(StartArgs),

    /// Show progress, or the results of the last measurement
    Status {
        /// Print the daemon's JSON instead of a table
        #[arg(long)]
        json: bool,
    },

    /// Stop a running measurement
    Cancel,

    /// Write the measured delay, trim and EQ into the routes
    Apply,

    /// Write the measured corrections as a CamillaDSP configuration
    Export {
        /// Sink whose channels the configuration covers (default: the one
        /// with the most measured speakers)
        #[arg(long)]
        sink: Option<String>,
        /// File to write (default: standard output)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

#[derive(Args, Debug)]
pub(crate) struct StartArgs {
    /// Speakers to measure, in order, comma separated (default: every
    /// speaker in the layout)
    #[arg(long, value_delimiter = ',')]
    speakers: Vec<String>,
    /// Input device: an id from `input list` or a device name (default:
    /// the system's default input)
    #[arg(long)]
    input: Option<String>,
    /// Length of each sweep, 1–10 s (default 3); longer is less noisy
    #[arg(long)]
    sweep_seconds: Option<f64>,
    /// Sweep level in dBFS, −40 to −3 (default −12)
    #[arg(long, allow_hyphen_values = true)]
    level_db: Option<f64>,
    /// Sweeps of each speaker to average, 1–5 (default 3). From 3 on, one
    /// that a sudden noise spoils is left out
    #[arg(long)]
    repeats: Option<usize>,
    /// Return once the measurement has started instead of waiting for it
    #[arg(long)]
    no_wait: bool,
}

pub(crate) async fn run(client: &ApiClient, cmd: CalibrationCommands) -> Result<()> {
    match cmd {
        CalibrationCommands::Start(args) => start(client, args).await,
        CalibrationCommands::Status { json } => {
            let status = client.get("/calibration/status").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                print!("{}", describe(&status));
            }
            Ok(())
        }
        CalibrationCommands::Cancel => {
            client.post("/calibration/cancel", None).await?;
            println!("Calibration cancelled");
            Ok(())
        }
        CalibrationCommands::Apply => {
            let routing = client.post("/calibration/apply", None).await?;
            let n = routing["routes"].as_array().map_or(0, Vec::len);
            println!("Calibration applied to {n} routes");
            Ok(())
        }
        CalibrationCommands::Export { sink, output } => {
            let path = match &sink {
                Some(s) => format!("/calibration/export?sink={}", encode(s)),
                None => "/calibration/export".to_string(),
            };
            let body = client.get(&path).await?;
            let text = body
                .as_str()
                .context("the daemon did not return a configuration")?;
            match output {
                Some(file) => {
                    std::fs::write(&file, text)
                        .with_context(|| format!("cannot write {}", file.display()))?;
                    eprintln!("Wrote {}", file.display());
                }
                None => print!("{text}"),
            }
            Ok(())
        }
    }
}

async fn start(client: &ApiClient, args: StartArgs) -> Result<()> {
    let mut body = json!({});
    if !args.speakers.is_empty() {
        body["speakers"] = json!(args.speakers);
    }
    if let Some(input) = &args.input {
        body["input_device"] = json!(input);
    }
    if let Some(s) = args.sweep_seconds {
        body["sweep_seconds"] = json!(s);
    }
    if let Some(l) = args.level_db {
        body["level_db"] = json!(l);
    }
    if let Some(n) = args.repeats {
        body["repeats"] = json!(n);
    }
    let status = client.post("/calibration/start", Some(body)).await?;
    let speakers = list(&status["speakers"]);
    eprintln!(
        "Measuring {} with the microphone at the listening position. Keep the room quiet.",
        speakers.join(", ")
    );
    if args.no_wait {
        println!("Calibration started; follow it with `audio-ninja calibration status`");
        return Ok(());
    }

    let status = follow(client, "/calibration/status", "", "/calibration/cancel").await?;
    match status["state"].as_str() {
        Some("done") => {
            print!("{}", describe(&status));
            println!("Run `audio-ninja calibration apply` to use these corrections.");
            Ok(())
        }
        Some("cancelled") => bail!("calibration was cancelled"),
        _ => bail!("calibration failed: {}", failure(&status)),
    }
}

/// Show how a run goes until it ends, and return what `path` says then.
/// Ctrl+C stops it. `run` is where in that answer the run is.
pub(crate) async fn follow(
    client: &ApiClient,
    path: &str,
    run: &str,
    cancel: &str,
) -> Result<Value> {
    let mut last = String::new();
    loop {
        let answer = tokio::select! {
            a = client.get(path) => a?,
            _ = tokio::signal::ctrl_c() => {
                let _ = client.post(cancel, None).await;
                eprintln!();
                bail!("cancelled");
            }
        };
        let status = answer.pointer(run).unwrap_or(&Value::Null);
        if !status["running"].as_bool().unwrap_or(false) {
            eprintln!();
            return Ok(answer);
        }
        let line = progress_line(status);
        if line != last {
            eprint!("\r{line:<56}");
            last = line;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Why it failed, and what to try.
pub(crate) fn failure(status: &Value) -> String {
    let error = status["error"].as_str().unwrap_or("unknown error");
    match status["louder_db"].as_f64() {
        Some(db) => format!("{error}\nTo measure louder, add --level-db {db:.0}"),
        None => error.to_string(),
    }
}

fn progress_line(status: &Value) -> String {
    let pct = (status["progress"].as_f64().unwrap_or(0.0) * 100.0).round();
    match (status["state"].as_str(), status["current_speaker"].as_str()) {
        (Some("analyzing"), _) => format!("Analysing… {pct:.0}%"),
        (_, Some(speaker)) if status["step"] == "noise" => {
            let noise = status["mic"]["noise_db"]
                .as_f64()
                .map_or(String::new(), |db| format!(" (room noise {db:.0} dBFS)"));
            format!("Listening before {speaker}… {pct:.0}%{noise}")
        }
        (_, Some(speaker)) => format!("Measuring {speaker}… {pct:.0}%"),
        _ => format!("Starting… {pct:.0}%"),
    }
}

fn list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Percent-encode a query value.
pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A human summary of a calibration status.
pub(crate) fn describe(status: &Value) -> String {
    let mut out = String::new();
    match status["state"].as_str().unwrap_or("idle") {
        "idle" => {
            out.push_str(
                "No calibration has run yet. Start one with `audio-ninja calibration start`.\n",
            );
            return out;
        }
        "measuring" | "analyzing" => {
            out.push_str(&progress_line(status));
            out.push('\n');
            return out;
        }
        "failed" => {
            out.push_str(&format!("Calibration failed: {}\n", failure(status)));
            return out;
        }
        "cancelled" => {
            out.push_str("Calibration was cancelled.\n");
            return out;
        }
        _ => {}
    }

    out.push_str(&format!(
        "{:<8} {:>9} {:>9} {:>7}  {}\n",
        "Speaker", "Delay", "Trim", "SNR", "EQ"
    ));
    for r in status["results"].as_array().into_iter().flatten() {
        let snr = r["snr_db"]
            .as_f64()
            .map_or("–".to_string(), |s| format!("{s:.0} dB"));
        let eq: Vec<String> = r["peq"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| {
                format!(
                    "{:.0} Hz {:+.1} dB Q{:.1}",
                    b["freq_hz"].as_f64().unwrap_or(0.0),
                    b["gain_db"].as_f64().unwrap_or(0.0),
                    b["q"].as_f64().unwrap_or(0.0)
                )
            })
            .collect();
        out.push_str(&format!(
            "{:<8} {:>6.2} ms {:>6.1} dB {:>7}  {}\n",
            r["speaker_id"].as_str().unwrap_or("?"),
            r["delay_ms"].as_f64().unwrap_or(0.0),
            r["trim_db"].as_f64().unwrap_or(0.0),
            snr,
            if eq.is_empty() {
                "none".to_string()
            } else {
                eq.join(", ")
            }
        ));
    }
    let repeats = status["request"]["repeats"].as_u64().unwrap_or(1);
    for r in status["results"].as_array().into_iter().flatten() {
        let used = r["sweeps_used"].as_u64().unwrap_or(repeats);
        if used < repeats {
            out.push_str(&format!(
                "{}: {} of {repeats} sweeps left out, spoiled by a sudden noise\n",
                r["speaker_id"].as_str().unwrap_or("?"),
                repeats - used
            ));
        }
    }
    if let Some(d) = status["drift_ppm"].as_f64() {
        out.push_str(&format!(
            "Clock drift between microphone and outputs: {d:.1} ppm\n"
        ));
    }
    for w in list(&status["warnings"]) {
        out.push_str(&format!("Warning: {w}\n"));
    }
    if status["applied"].as_bool() == Some(true) {
        out.push_str("These corrections are applied to the routes.\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_describe_results() {
        let status = json!({
            "state": "done", "running": false, "progress": 1.0,
            "drift_ppm": 0.4, "warnings": ["speaker SR is barely above the noise"],
            "applied": false, "request": { "repeats": 3 },
            "results": [
                { "speaker_id": "FL", "delay_ms": 2.5, "trim_db": -3.0, "snr_db": 58.2, "sweeps_used": 2,
                  "peq": [{ "freq_hz": 59.9, "gain_db": -7.5, "q": 4.32 }] },
                { "speaker_id": "FR", "delay_ms": 0.0, "trim_db": 0.0, "snr_db": null, "sweeps_used": 3, "peq": [] }
            ]
        });
        let text = describe(&status);
        assert!(
            text.contains("FL         2.50 ms   -3.0 dB   58 dB  60 Hz -7.5 dB Q4.3"),
            "{text}"
        );
        assert!(
            text.contains("FR         0.00 ms    0.0 dB       –  none"),
            "{text}"
        );
        assert!(text.contains("0.4 ppm"));
        assert!(text.contains("Warning: speaker SR"));
        assert!(
            text.contains("FL: 1 of 3 sweeps left out, spoiled by a sudden noise\n"),
            "{text}"
        );
        assert!(!text.contains("FR: "), "{text}");
    }

    #[test]
    fn test_describe_other_states() {
        assert!(describe(&json!({ "state": "idle" })).contains("calibration start"));
        assert!(
            describe(&json!({ "state": "failed", "error": "no microphone" }))
                .contains("no microphone")
        );
        let running = json!({ "state": "measuring", "progress": 0.42, "current_speaker": "C" });
        assert_eq!(describe(&running), "Measuring C… 42%\n");
        let running = json!({
            "state": "measuring", "progress": 0.42, "current_speaker": "C", "step": "noise",
            "mic": { "level_db": -61.7, "noise_db": -61.7 }
        });
        assert_eq!(
            describe(&running),
            "Listening before C… 42% (room noise -62 dBFS)\n"
        );
        let noisy = json!({ "state": "failed", "error": "too noisy below 200 Hz. Is a fan or \
                            dishwasher running?", "louder_db": -6.0 });
        assert_eq!(
            describe(&noisy),
            "Calibration failed: too noisy below 200 Hz. Is a fan or dishwasher running?\n\
             To measure louder, add --level-db -6\n"
        );
    }

    #[test]
    fn test_encode() {
        assert_eq!(encode("null:8"), "null%3A8");
        assert_eq!(
            encode("cpal:hdmi:CARD=PCH,DEV=0"),
            "cpal%3Ahdmi%3ACARD%3DPCH%2CDEV%3D0"
        );
    }
}
