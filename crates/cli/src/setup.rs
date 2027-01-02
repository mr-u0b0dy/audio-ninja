// SPDX-License-Identifier: Apache-2.0

//! Commands for the engine setup: sinks, routing, processing, meters,
//! latency and the stored config.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};

use crate::ApiClient;

#[derive(Subcommand, Debug)]
pub enum SinkCommands {
    /// List the sinks that can be opened
    List {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Choose the sink auto routing plays to
    Default {
        /// Sink id, e.g. `cpal:default` or `null:8`
        sink_id: String,
    },
    /// Choose what a network speaker or Snapcast client is sent
    ///
    /// Opus takes about an eighth of the bandwidth of PCM, FLAC (Snapcast
    /// only) about two thirds without losing anything. Changing it restarts
    /// that speaker's stream.
    Codec {
        /// Sink id: `rtp:<speaker>` or `snapcast:<client>`
        sink_id: String,
        /// pcm, flac or opus
        codec: String,
    },
    /// Choose how an output of this computer is used
    ///
    /// A Bluetooth speaker plays a stereo mix of everything (a stereo zone),
    /// a little behind the room. As one speaker it can be wired to a single
    /// speaker of the layout instead: everything else then plays later to
    /// stay in time with it (about 200 ms), and its sync can wander. Any
    /// other output with two channels can be made a stereo zone too.
    Use {
        /// Sink id, e.g. `cpal:JBL Flip 5`
        sink_id: String,
        /// speakers, stereo-zone, one-speaker, or auto
        #[arg(value_parser = ["speakers", "stereo-zone", "one-speaker", "auto"])]
        use_as: Option<String>,
        /// Whether it is a Bluetooth output: yes, no, or auto (on Linux this
        /// cannot always be told)
        #[arg(long, value_parser = ["yes", "no", "auto"])]
        bluetooth: Option<String>,
        /// Time in ms from sending it audio until it is heard, 0-350, or auto
        #[arg(long)]
        latency: Option<String>,
        /// Don't ask before everything else is made to wait for it
        #[arg(long, short)]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum RoutingCommands {
    /// Show which speaker plays on which sink channel
    Show {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Wire speakers to sink channels, replacing the current routes
    ///
    /// Each route is `SPEAKER=SINK@CHANNEL`, optionally followed by
    /// `,trim=DB` and `,delay=MS`, e.g. `FL=null:8@0,trim=-3,delay=1.5`.
    Set {
        #[arg(required = true, value_name = "ROUTE")]
        routes: Vec<String>,
    },
    /// Replace the routes with those in a JSON file (`[{"speaker_id": ...}]`)
    Load { file: std::path::PathBuf },
    /// Drop all routes: play to the default sink
    Auto,
    /// Play a test tone on one speaker: 1 kHz, or 50 Hz on a subwoofer
    Tone { speaker_id: String },
    /// Stop the test tone
    ToneOff,
}

#[derive(Subcommand, Debug)]
pub enum ProcessingCommands {
    /// Show the processing settings
    Show,
    /// Change some settings; the others stay as they are
    Set {
        /// television, streaming_music, film_theatrical, film_home, a target
        /// in LUFS (e.g. -18), or off
        #[arg(long, allow_hyphen_values = true)]
        loudness: Option<String>,
        /// speech, music, cinema or off
        #[arg(long)]
        drc: Option<String>,
        /// Limiter headroom below full scale, in dB
        #[arg(long)]
        headroom: Option<f32>,
        /// Binaural downmix for headphones
        #[arg(long)]
        binaural: Option<bool>,
        /// Whose ears headphones play for: measured (the ones included), own
        /// (from `processing ears`) or model (a formula, without ears)
        #[arg(long, value_parser = ["measured", "own", "model"])]
        ears: Option<String>,
        /// Playback volume in dB, -80 (silent) to 0 (full)
        #[arg(long, allow_hyphen_values = true)]
        volume: Option<f32>,
        /// Where stereo and mono play: front (front speakers only) or fill
        /// (every speaker)
        #[arg(long, value_parser = ["front", "fill"])]
        spread: Option<String>,
    },
    /// Show the ears that headphones can play for, or load your own
    ///
    /// Your own come from a SOFA file, and are used from then on.
    Ears {
        /// A SOFA file with measured ears
        file: Option<std::path::PathBuf>,
        /// Forget the ears that you loaded
        #[arg(long, conflicts_with = "file")]
        forget: bool,
    },
    /// Turn loudness, DRC and binaural off
    Off,
}

/// A sink's kind, with "Stereo zone" for sinks that play a downmix of the
/// whole layout, "One speaker" for a Bluetooth output that is one, and the codec of sinks where it was chosen.
pub(crate) fn kind_label(sink: &Value) -> String {
    let local = &sink["local"];
    let kind = match local["bluetooth"].as_bool() {
        Some(true) if local["le_audio"] == true => "bluetooth LE Audio".to_string(),
        Some(true) => "bluetooth".to_string(),
        _ => sink["kind"].as_str().unwrap_or("").to_string(),
    };
    if local["use_as"] == "one_speaker" {
        return format!("{kind} (One speaker)");
    }
    if sink["capabilities"]["stereo_zone"] == true {
        return format!("{kind} (Stereo zone)");
    }
    let codec = &sink["codec"];
    match (codec["selected"].as_str(), codec["active"].as_str()) {
        (Some(chosen), Some(sent)) if chosen != sent => {
            format!("{kind} ({sent}: it cannot play {chosen})")
        }
        (Some(chosen), _) if chosen != "pcm" => format!("{kind} ({chosen})"),
        _ => kind,
    }
}

/// ", battery 18%: charge soon"; nothing for a sink that reports none.
fn battery_text(battery: &Value) -> String {
    let Some(percent) = battery["percent"].as_u64() else {
        return String::new();
    };
    let state = match battery["charging"].as_bool() {
        Some(true) => ", charging",
        _ if percent <= 20 => ": charge soon",
        _ => "",
    };
    format!(", battery {percent}%{state}")
}

/// The network speakers that ask for what they hear, apart from the room's
/// outputs; nothing if there are none.
fn listeners_text(listeners: &Value) -> String {
    let mut out = String::new();
    for l in listeners.as_array().into_iter().flatten() {
        let text = |k: &str| l[k].as_str().unwrap_or("?");
        let hears = match text("mode") {
            "binaural" => "the whole layout, on headphones".to_string(),
            "stereo_zone" => "a stereo mix of the whole layout".to_string(),
            m => match m.strip_prefix("channel:") {
                Some(id) => format!("speaker {id}"),
                None => m.to_string(),
            },
        };
        let facing = match l["facing"].as_i64() {
            Some(f) if f != 0 => format!(", facing {f}°"),
            _ => String::new(),
        };
        let problem = l["problem"]
            .as_str()
            .map_or(String::new(), |p| format!(" ({p})"));
        out += &format!("   {:<40} {hears}{facing}{problem}\n", text("id"));
    }
    if !out.is_empty() {
        out.insert_str(0, "\nSpeakers that ask for what they hear:\n");
    }
    out
}

pub async fn sinks(client: &ApiClient, cmd: SinkCommands) -> Result<()> {
    match cmd {
        SinkCommands::List { json } => {
            let v = client.get("/sinks").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            let default = v["default_sink"].as_str().unwrap_or("");
            let active: Vec<&str> = v["active"]
                .as_array()
                .map(|a| a.iter().filter_map(|s| s["id"].as_str()).collect())
                .unwrap_or_default();
            println!("{:<3} {:<40} {:>8}  kind", "", "sink", "channels");
            for s in v["sinks"].as_array().into_iter().flatten() {
                let id = s["id"].as_str().unwrap_or("?");
                let mark = match (id == default, active.contains(&id)) {
                    (true, true) => "*>",
                    (true, false) => "* ",
                    (false, true) => " >",
                    _ => "  ",
                };
                println!(
                    "{:<3} {:<40} {:>8}  {}{}",
                    mark,
                    id,
                    s["capabilities"]["max_channels"].as_u64().unwrap_or(0),
                    kind_label(s),
                    battery_text(&s["battery"])
                );
            }
            println!("\n* default sink   > open now");
            if let Some(ms) = v["added_delay_ms"].as_f64().filter(|ms| *ms >= 1.0) {
                println!(
                    "Everything plays {ms:.0} ms later to stay in time with a Bluetooth speaker."
                );
            }
            print!("{}", listeners_text(&v["listeners"]));
        }
        SinkCommands::Default { sink_id } => {
            client
                .post("/sinks/default", Some(json!({ "sink_id": sink_id })))
                .await?;
            println!("Default sink: {sink_id}");
        }
        SinkCommands::Codec { sink_id, codec } => {
            let v = client
                .post(
                    "/sinks/codec",
                    Some(json!({ "sink_id": sink_id, "codec": codec })),
                )
                .await?;
            let status = &v["codec"];
            let chosen = status["selected"].as_str().unwrap_or(&codec);
            println!("{sink_id}: {chosen}");
            if let Some(sent) = status["active"].as_str().filter(|s| *s != chosen) {
                println!("It cannot play {chosen} yet (update audio-ninja-speaker on it), so it gets {sent}.");
            }
        }
        SinkCommands::Use {
            sink_id,
            use_as,
            bluetooth,
            latency,
            yes,
        } => {
            let body = use_request(
                &sink_id,
                use_as.as_deref(),
                bluetooth.as_deref(),
                latency.as_deref(),
            )?;
            if use_as.as_deref() == Some("one-speaker") && !yes {
                let v = client.get("/sinks").await?;
                let known = v["sinks"].as_array().into_iter().flatten();
                let expected = known
                    .filter(|s| s["id"] == sink_id.as_str())
                    .find_map(|s| s["local"]["expected_latency_ms"].as_u64())
                    .filter(|ms| *ms > 0)
                    .unwrap_or(200);
                let ms = body["latency_ms"].as_u64().unwrap_or(expected);
                if !confirm_one_speaker(&sink_id, ms)? {
                    println!("Nothing changed.");
                    return Ok(());
                }
            }
            let v = client.post("/sinks/use", Some(body)).await?;
            println!("{sink_id}: {}", kind_label(&v["sink"]));
            if v["sink"]["local"]["bluetooth"] == true {
                let local = &v["sink"]["local"];
                let ms = &local["expected_latency_ms"];
                let plausible = if local["le_audio"] == true { 50 } else { 100 };
                let guess = match local["latency_ms"].is_null() {
                    true => format!(", unless it reports {plausible} ms or more itself"),
                    false => String::new(),
                };
                println!("Bluetooth delay: {ms} ms{guess}");
            }
            if let Some(warning) = v["warning"].as_str() {
                println!("{warning}");
            }
        }
    }
    Ok(())
}

/// The body of `POST /sinks/use`: what was given, `null` for `auto`.
fn use_request(
    sink_id: &str,
    use_as: Option<&str>,
    bluetooth: Option<&str>,
    latency: Option<&str>,
) -> Result<Value> {
    let mut body = json!({ "sink_id": sink_id });
    if let Some(u) = use_as {
        body["use_as"] = match u {
            "auto" => Value::Null,
            u => json!(u.replace('-', "_")),
        };
    }
    if let Some(b) = bluetooth {
        body["bluetooth"] = match b {
            "auto" => Value::Null,
            b => json!(b == "yes"),
        };
    }
    if let Some(l) = latency {
        body["latency_ms"] = match l {
            "auto" => Value::Null,
            l => json!(l
                .parse::<u32>()
                .with_context(|| format!("--latency {l}: expected a number of ms, or auto"))?),
        };
    }
    if body.as_object().is_some_and(|b| b.len() == 1) {
        bail!("say what to change: speakers, stereo-zone, one-speaker or auto, --bluetooth or --latency");
    }
    Ok(body)
}

/// Warn about what one Bluetooth speaker does to the rest, and ask. Without a
/// terminal to ask on it needs `--yes`.
fn confirm_one_speaker(sink_id: &str, latency_ms: u64) -> Result<bool> {
    use std::io::{BufRead, IsTerminal, Write};
    println!(
        "Everything else will play about {latency_ms} ms later to stay in time with {sink_id}, \
         and its sync can wander."
    );
    if !std::io::stdin().is_terminal() {
        bail!("add --yes to use it as one speaker");
    }
    print!("Use it as one speaker? [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
}

pub async fn routing(client: &ApiClient, cmd: RoutingCommands) -> Result<()> {
    match cmd {
        RoutingCommands::Show { json } => {
            let v = client.get("/routing").await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print_routing(&v);
            }
        }
        RoutingCommands::Set { routes } => {
            let routes = routes
                .iter()
                .map(|r| parse_route(r))
                .collect::<Result<Vec<_>>>()?;
            let v = client
                .post("/routing", Some(json!({ "routes": routes })))
                .await?;
            print_routing(&v);
        }
        RoutingCommands::Load { file } => {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("reading {}", file.display()))?;
            let routes: Value = serde_json::from_str(&text)
                .with_context(|| format!("{} is not JSON", file.display()))?;
            // Accept a bare list or a saved `routing show --json`.
            let routes = match routes.get("routes") {
                Some(r) => r.clone(),
                None => routes,
            };
            let v = client
                .post("/routing", Some(json!({ "routes": routes })))
                .await?;
            print_routing(&v);
        }
        RoutingCommands::Auto => {
            client
                .post("/routing", Some(json!({ "routes": [] })))
                .await?;
            println!("Routing: auto (everything plays to the default sink)");
        }
        RoutingCommands::Tone { speaker_id } => {
            client
                .post(
                    "/routing/test-tone",
                    Some(json!({ "speaker_id": speaker_id })),
                )
                .await?;
            println!(
                "Test tone on {speaker_id} (1 kHz, -20 dBFS). Stop it with `routing tone-off`."
            );
        }
        RoutingCommands::ToneOff => {
            client
                .post("/routing/test-tone", Some(json!({ "speaker_id": null })))
                .await?;
            println!("Test tone off");
        }
    }
    Ok(())
}

fn print_routing(v: &Value) {
    println!(
        "Mode: {}   default sink: {}",
        v["mode"].as_str().unwrap_or("?"),
        v["default_sink"].as_str().unwrap_or("none")
    );
    let routes = v["routes"].as_array().cloned().unwrap_or_default();
    if routes.is_empty() {
        println!("No routes: the layout's speakers play to the default sink.");
        return;
    }
    println!(
        "\n{:<8} {:<36} {:>7} {:>9} {:>10}",
        "speaker", "sink", "channel", "trim dB", "delay ms"
    );
    for r in routes {
        println!(
            "{:<8} {:<36} {:>7} {:>9.1} {:>10.2}",
            r["speaker_id"].as_str().unwrap_or("?"),
            r["sink_id"].as_str().unwrap_or("?"),
            r["channel"].as_u64().unwrap_or(0),
            r["trim_db"].as_f64().unwrap_or(0.0),
            r["delay_ms"].as_f64().unwrap_or(0.0)
        );
    }
}

/// `SPEAKER=SINK@CHANNEL[,trim=DB][,delay=MS]` → a route object.
pub fn parse_route(spec: &str) -> Result<Value> {
    let (speaker, rest) = spec
        .split_once('=')
        .with_context(|| format!("`{spec}`: expected SPEAKER=SINK@CHANNEL"))?;
    // Sink ids may contain `:` and `,` (ALSA names do), so split at the
    // last `@` first; options come after the channel.
    let (sink, after) = rest
        .rsplit_once('@')
        .with_context(|| format!("`{spec}`: expected SINK@CHANNEL after `=`"))?;
    let mut parts = after.split(',');
    let channel = parts.next().unwrap_or_default();
    let channel: usize = channel
        .parse()
        .with_context(|| format!("`{spec}`: channel `{channel}` is not a number"))?;
    if speaker.is_empty() || sink.is_empty() {
        bail!("`{spec}`: speaker and sink must not be empty");
    }
    let mut route = json!({
        "speaker_id": speaker,
        "sink_id": sink,
        "channel": channel,
        "trim_db": 0.0,
        "delay_ms": 0.0,
    });
    for opt in parts {
        let (key, value) = opt
            .split_once('=')
            .with_context(|| format!("`{spec}`: expected trim=DB or delay=MS, got `{opt}`"))?;
        let value: f64 = value
            .parse()
            .with_context(|| format!("`{spec}`: `{value}` is not a number"))?;
        match key {
            "trim" => route["trim_db"] = json!(value),
            "delay" => route["delay_ms"] = json!(value),
            _ => bail!("`{spec}`: unknown option `{key}` (use trim or delay)"),
        }
    }
    Ok(route)
}

/// Parse a volume argument: dB in -80..=0, or `mute`.
pub fn parse_volume(arg: &str) -> Result<f32> {
    if arg.eq_ignore_ascii_case("mute") {
        return Ok(-80.0);
    }
    let db: f32 = arg
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("volume must be a number of dB (-80 to 0) or mute"))?;
    if !(-80.0..=0.0).contains(&db) {
        bail!("volume must be between -80 and 0 dB");
    }
    Ok(db)
}

pub async fn volume(client: &ApiClient, arg: Option<&str>) -> Result<()> {
    let mut cfg = client.get("/processing").await?;
    if let Some(arg) = arg {
        cfg["volume_db"] = json!(parse_volume(arg)?);
        cfg = client.post("/processing", Some(cfg)).await?;
    }
    match cfg["volume_db"].as_f64() {
        Some(v) if v <= -80.0 => println!("Volume: muted"),
        Some(v) => println!("Volume: {v} dB"),
        None => println!("Volume: 0 dB"),
    }
    Ok(())
}

pub async fn processing(client: &ApiClient, cmd: ProcessingCommands) -> Result<()> {
    let cfg = match cmd {
        ProcessingCommands::Ears { file, forget } => return ears(client, file, forget).await,
        ProcessingCommands::Show => client.get("/processing").await?,
        ProcessingCommands::Off => {
            let mut cfg = client.get("/processing").await?;
            cfg["loudness"] = Value::Null;
            cfg["drc"] = Value::Null;
            cfg["binaural"] = json!(false);
            client.post("/processing", Some(cfg)).await?
        }
        ProcessingCommands::Set {
            loudness,
            drc,
            headroom,
            binaural,
            ears,
            volume,
            spread,
        } => {
            let mut cfg = client.get("/processing").await?;
            if let Some(l) = loudness {
                cfg["loudness"] = parse_loudness(&l)?;
            }
            if let Some(d) = drc {
                cfg["drc"] = parse_drc(&d)?;
            }
            if let Some(h) = headroom {
                cfg["headroom_db"] = json!(h);
            }
            if let Some(b) = binaural {
                cfg["binaural"] = json!(b);
            }
            if let Some(e) = ears {
                cfg["ears"] = json!(e);
            }
            if let Some(v) = volume {
                cfg["volume_db"] = json!(v);
            }
            if let Some(s) = spread {
                cfg["spread"] = json!(s);
            }
            client.post("/processing", Some(cfg)).await?
        }
    };
    let loudness = match &cfg["loudness"] {
        Value::Null => "off".to_string(),
        Value::String(s) => s.clone(),
        v => match v["custom"]["lufs"].as_f64() {
            Some(l) => format!("{l} LUFS"),
            None => v.to_string(),
        },
    };
    println!("Loudness:  {loudness}");
    println!("DRC:       {}", cfg["drc"].as_str().unwrap_or("off"));
    println!("Headroom:  {} dB", cfg["headroom_db"]);
    match cfg["volume_db"].as_f64() {
        Some(v) if v <= -80.0 => println!("Volume:    muted"),
        Some(v) => println!("Volume:    {v} dB"),
        None => {}
    }
    if let Some(s) = cfg["spread"].as_str() {
        println!("Stereo:    {s}");
    }
    println!(
        "Binaural:  {}",
        if cfg["binaural"].as_bool() == Some(true) {
            "on"
        } else {
            "off"
        }
    );
    if let Some(e) = cfg["ears"].as_str() {
        println!("Ears:      {e}");
    }
    if cfg["tone"].is_object() {
        println!("Tone:      {}", crate::tone::summary(&cfg["tone"]));
    }
    Ok(())
}

async fn ears(client: &ApiClient, file: Option<std::path::PathBuf>, forget: bool) -> Result<()> {
    let view = match file {
        Some(path) => {
            let reading = || format!("reading {}", path.display());
            let file = tokio::fs::File::open(&path).await.with_context(reading)?;
            let len = file.metadata().await.with_context(reading)?.len();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let to = format!("/processing/ears?name={}", crate::library::encode(&name));
            let view = client.send_file(&to, file, len).await?;
            println!("Headphones play for your own ears now.");
            view
        }
        None => {
            if forget {
                client.delete("/processing/ears").await?;
            }
            client.get("/processing/ears").await?
        }
    };
    for which in ["measured", "own"] {
        println!("{which:<9} {}", describe_ears(&view[which]));
    }
    Ok(())
}

/// "KEMAR dummy head (MIT, 1994): 710 directions, from -40° to 90° up"
fn describe_ears(about: &Value) -> String {
    match about["name"].as_str() {
        Some(name) => format!(
            "{}: {} directions, from {}° to {}° up",
            if name.is_empty() { "unnamed" } else { name },
            about["directions"],
            about["lowest"].as_f64().unwrap_or(0.0),
            about["highest"].as_f64().unwrap_or(0.0),
        ),
        None => "none; load a SOFA file with `audio-ninja processing ears <FILE>`".into(),
    }
}

pub fn parse_loudness(s: &str) -> Result<Value> {
    Ok(match s {
        "off" | "none" => Value::Null,
        "television" | "streaming_music" | "film_theatrical" | "film_home" => json!(s),
        other => {
            let lufs: f64 = other.parse().with_context(|| {
                format!(
                    "loudness `{other}`: use television, streaming_music, \
                     film_theatrical, film_home, a LUFS value or off"
                )
            })?;
            json!({ "custom": { "lufs": lufs } })
        }
    })
}

/// A loudness target in LUFS: a preset name or a number.
pub fn target_lufs(s: &str) -> Result<f64> {
    Ok(match s {
        "television" => -23.0,
        "streaming_music" => -14.0,
        "film_theatrical" => -27.0,
        "film_home" => -20.0,
        other => other.parse().with_context(|| {
            format!(
                "target `{other}`: use television, streaming_music, film_theatrical, \
                 film_home or a LUFS value"
            )
        })?,
    })
}

/// Integrated loudness, loudest 400 ms and sample peak of a file.
pub fn measure_file(path: &std::path::Path) -> Result<Value> {
    use audio_ninja::decode::FileDecoder;
    use audio_ninja::loudness::GatedLoudness;
    let mut decoder =
        FileDecoder::open(path).with_context(|| format!("opening {}", path.display()))?;
    let info = decoder.info().clone();
    let mut meter = GatedLoudness::new(info.sample_rate);
    let (mut peak, mut max_momentary, mut frames) = (0.0f32, f64::NEG_INFINITY, 0u64);
    while let Some(block) = decoder.read_block(4096)? {
        frames += block.frame_len() as u64;
        for c in &block.channels {
            peak = c.iter().fold(peak, |m, v| m.max(v.abs()));
        }
        meter.add(&block);
        if let Some(m) = meter.momentary() {
            max_momentary = max_momentary.max(m);
        }
    }
    let db = |v: f64| (v.is_finite()).then(|| (v * 10.0).round() / 10.0);
    Ok(json!({
        "file": path.display().to_string(),
        "sample_rate": info.sample_rate,
        "channels": info.channels,
        "seconds": frames as f64 / info.sample_rate as f64,
        "integrated_lufs": meter.integrated().and_then(db),
        "max_momentary_lufs": db(max_momentary),
        "sample_peak_dbfs": db(20.0 * (peak as f64).log10()),
    }))
}

pub fn loudness_file(path: &std::path::Path, target: Option<&str>, json_out: bool) -> Result<()> {
    let mut v = measure_file(path)?;
    if let Some(t) = target {
        let t = target_lufs(t)?;
        v["target_lufs"] = json!(t);
        v["gain_db"] = json!(v["integrated_lufs"]
            .as_f64()
            .map(|l| ((t - l) * 10.0).round() / 10.0));
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    let show = |k: &str, unit: &str| match v[k].as_f64() {
        Some(x) => format!("{x:.1} {unit}"),
        None => "- (silent)".to_string(),
    };
    println!(
        "{} ({} Hz, {} ch, {:.1} s)",
        v["file"].as_str().unwrap_or("?"),
        v["sample_rate"],
        v["channels"],
        v["seconds"].as_f64().unwrap_or(0.0)
    );
    println!("Integrated:     {}", show("integrated_lufs", "LUFS"));
    println!("Loudest 400 ms: {}", show("max_momentary_lufs", "LUFS"));
    println!("Sample peak:    {}", show("sample_peak_dbfs", "dBFS"));
    if v.get("target_lufs").is_some() {
        println!(
            "Gain to {:.1} LUFS: {}",
            v["target_lufs"].as_f64().unwrap_or(0.0),
            match v["gain_db"].as_f64() {
                Some(g) => format!("{g:+.1} dB"),
                None => "-".into(),
            }
        );
    }
    Ok(())
}

pub fn parse_drc(s: &str) -> Result<Value> {
    Ok(match s {
        "off" | "none" => Value::Null,
        "speech" | "music" | "cinema" => json!(s),
        other => bail!("drc `{other}`: use speech, music, cinema or off"),
    })
}

pub async fn levels(client: &ApiClient, watch: bool) -> Result<()> {
    loop {
        let v = client.get("/stats/audio-levels").await?;
        if watch {
            // Clear the screen and home the cursor.
            print!("\x1b[H\x1b[2J");
        }
        print_levels(&v);
        if !watch {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn print_levels(v: &Value) {
    let speakers = v["speakers"].as_array().cloned().unwrap_or_default();
    let rows: Vec<(String, &Value)> = if speakers.is_empty() {
        v["channels"]
            .as_array()
            .map(|c| {
                c.iter()
                    .enumerate()
                    .map(|(i, l)| (format!("ch {}", i + 1), l))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        speakers
            .iter()
            .map(|s| (s["speaker_id"].as_str().unwrap_or("?").to_string(), s))
            .collect()
    };
    if rows.is_empty() {
        println!("No levels: nothing is playing.");
        return;
    }
    println!("{:<6} {:>8} {:>8}", "", "peak dB", "rms dB");
    for (name, l) in rows {
        let peak = l["peak_db"].as_f64().unwrap_or(-120.0);
        let rms = l["rms_db"].as_f64().unwrap_or(-120.0);
        let clip = if l["clipped"].as_bool() == Some(true) {
            " CLIP"
        } else {
            ""
        };
        println!(
            "{:<6} {:>8.1} {:>8.1}  {}{}",
            name,
            peak,
            rms,
            meter_bar(peak),
            clip
        );
    }
}

/// A 30-character bar from -60 to 0 dBFS.
fn meter_bar(db: f64) -> String {
    const WIDTH: usize = 30;
    let fill = (((db + 60.0) / 60.0).clamp(0.0, 1.0) * WIDTH as f64).round() as usize;
    format!("[{}{}]", "#".repeat(fill), " ".repeat(WIDTH - fill))
}

pub async fn latency(client: &ApiClient) -> Result<()> {
    let v = client.get("/stats/latency").await?;
    let sinks = v["sinks"].as_array().cloned().unwrap_or_default();
    if sinks.is_empty() {
        println!("No sink is open yet: load a file or start the test tone.");
        return Ok(());
    }
    for s in sinks {
        println!(
            "{}{}: {:.1} ms",
            s["id"].as_str().unwrap_or("?"),
            if s["master"].as_bool() == Some(true) {
                " (master)"
            } else {
                ""
            },
            s["total_ms"].as_f64().unwrap_or(0.0)
        );
        for st in s["stages"].as_array().into_iter().flatten() {
            println!(
                "  {:<10} {:>7.1} ms",
                st["name"].as_str().unwrap_or("?"),
                st["ms"].as_f64().unwrap_or(0.0)
            );
        }
    }
    match v["timeline_error_ms"].as_f64() {
        Some(e) => println!("\nTimeline error: {e:+.2} ms (behind is +)"),
        None => println!("\nTimeline error: - (not playing)"),
    }
    Ok(())
}

pub async fn aes67(client: &ApiClient, json_out: bool, sdp_only: bool) -> Result<()> {
    let v = client.get("/aes67").await?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    if v["enabled"].as_bool() != Some(true) {
        println!("AES67 is off: start the daemon with --aes67-dest <group:port>.");
        return Ok(());
    }
    if sdp_only {
        print!("{}", v["sdp"].as_str().unwrap_or_default());
        return Ok(());
    }
    print!("{}", describe_aes67(&v));
    Ok(())
}

/// The human-readable AES67 status.
pub fn describe_aes67(v: &Value) -> String {
    let s = |k: &str| v[k].as_str().unwrap_or("?").to_string();
    let p = &v["ptp"];
    let mut out = format!(
        "{} → {} from {}, {} channels, {} ms latency{}\n",
        s("name"),
        s("destination"),
        s("source"),
        v["channels"],
        v["latency_ms"].as_f64().unwrap_or(0.0),
        if v["in_use"].as_bool() == Some(true) {
            ", in use"
        } else {
            ""
        }
    );
    if let Some(url) = v["rtsp_url"].as_str() {
        out += &format!("Description for RAVENNA equipment: {url}\n");
    }
    let role = p["role"].as_str().unwrap_or("?");
    out += &format!(
        "PTP domain {}: {}{}\n",
        p["domain"],
        match role {
            "leading" => "leading (this daemon is the grandmaster)".to_string(),
            "following" => format!(
                "following {}{}",
                p["grandmaster"].as_str().unwrap_or("?"),
                p["master_address"]
                    .as_str()
                    .map(|a| format!(" at {a}"))
                    .unwrap_or_default()
            ),
            _ => "listening (no time yet, so nothing is sent)".to_string(),
        },
        p["path_delay_us"]
            .as_f64()
            .map(|d| format!(", path delay {d:.0} µs"))
            .unwrap_or_default()
    );
    out
}

pub async fn config(client: &ApiClient, json_out: bool) -> Result<()> {
    let v = client.get("/config").await?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    match v["path"].as_str() {
        Some(path) => println!(
            "Setup file: {path}{}",
            if v["persistent"].as_bool() == Some(true) {
                ""
            } else {
                " (read-only: changes are not saved)"
            }
        ),
        None => println!("The setup is not saved (daemon started with --no-config)."),
    }
    for w in v["warnings"].as_array().into_iter().flatten() {
        println!("warning: {}", w.as_str().unwrap_or_default());
    }
    if !v["config"].is_null() {
        println!("\n{}", serde_json::to_string_pretty(&v["config"])?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_battery_text() {
        let text = |percent, charging| {
            battery_text(&json!({ "percent": percent, "charging": charging, "updated_at": 1 }))
        };
        assert_eq!(text(72, json!(false)), ", battery 72%");
        assert_eq!(text(20, json!(null)), ", battery 20%: charge soon");
        assert_eq!(text(4, json!(true)), ", battery 4%, charging");
        assert_eq!(battery_text(&Value::Null), "");
    }

    #[test]
    fn test_stereo_zones_are_labelled() {
        let zone = json!({"kind": "dlna", "capabilities": {"stereo_zone": true}});
        assert_eq!(kind_label(&zone), "dlna (Stereo zone)");
        let plain = json!({"kind": "local_device", "capabilities": {"stereo_zone": false}});
        assert_eq!(kind_label(&plain), "local_device");
    }

    use super::*;

    #[test]
    fn test_bluetooth_outputs_are_labelled() {
        let mut sink = json!({
            "kind": "local_device",
            "capabilities": { "stereo_zone": true },
            "local": { "bluetooth": true, "use_as": "stereo_zone" },
        });
        assert_eq!(kind_label(&sink), "bluetooth (Stereo zone)");
        sink["local"]["le_audio"] = json!(true);
        assert_eq!(kind_label(&sink), "bluetooth LE Audio (Stereo zone)");
        sink["local"]["le_audio"] = json!(false);
        sink["local"]["use_as"] = json!("one_speaker");
        sink["capabilities"]["stereo_zone"] = json!(false);
        assert_eq!(kind_label(&sink), "bluetooth (One speaker)");
        sink["local"] = json!({ "bluetooth": false, "use_as": "speakers" });
        assert_eq!(kind_label(&sink), "local_device");
    }

    #[test]
    fn test_use_request() {
        assert_eq!(
            use_request("cpal:x", Some("one-speaker"), Some("yes"), Some("180")).unwrap(),
            json!({"sink_id": "cpal:x", "use_as": "one_speaker", "bluetooth": true, "latency_ms": 180})
        );
        // `auto` clears a choice; what is not given is not touched.
        assert_eq!(
            use_request("cpal:x", Some("auto"), None, Some("auto")).unwrap(),
            json!({"sink_id": "cpal:x", "use_as": null, "latency_ms": null})
        );
        assert!(use_request("cpal:x", None, None, None).is_err());
        assert!(use_request("cpal:x", None, None, Some("soon")).is_err());
    }

    #[test]
    fn test_listeners_are_told_apart() {
        assert_eq!(listeners_text(&Value::Null), "");
        assert_eq!(listeners_text(&json!([])), "");
        let text = listeners_text(&json!([
            {"id": "rtp:phone", "mode": "binaural", "facing": -90, "problem": null},
            {"id": "rtp:one", "mode": "channel:TFL", "facing": 0,
             "problem": "speaker TFL is not in the layout"},
        ]));
        assert!(text.contains("the whole layout, on headphones, facing -90°\n"));
        assert!(text.contains("speaker TFL (speaker TFL is not in the layout)\n"));
    }

    #[test]
    fn test_parse_volume() {
        assert_eq!(parse_volume("-12").unwrap(), -12.0);
        assert_eq!(parse_volume("-6.5dB").unwrap(), -6.5);
        assert_eq!(parse_volume("0").unwrap(), 0.0);
        assert_eq!(parse_volume("MUTE").unwrap(), -80.0);
        assert!(parse_volume("3").is_err(), "no boost");
        assert!(parse_volume("-90").is_err());
        assert!(parse_volume("loud").is_err());
    }

    #[test]
    fn test_measure_file_and_targets() {
        let path = std::env::temp_dir().join(format!("an-loudness-{}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        // 997 Hz at 0 dBFS in the left channel: -3.0 LUFS by definition.
        for i in 0..48_000 * 3 {
            let s = (2.0 * std::f32::consts::PI * 997.0 * i as f32 / 48_000.0).sin();
            w.write_sample(s).unwrap();
            w.write_sample(0.0f32).unwrap();
        }
        w.finalize().unwrap();
        let v = measure_file(&path);
        std::fs::remove_file(&path).unwrap();
        let v = v.unwrap();
        assert_eq!(v["integrated_lufs"], -3.0);
        assert_eq!(v["sample_peak_dbfs"], 0.0);
        assert_eq!(v["seconds"], 3.0);
        assert_eq!(target_lufs("streaming_music").unwrap(), -14.0);
        assert_eq!(target_lufs("-18.5").unwrap(), -18.5);
        assert!(target_lufs("loud").is_err());
    }

    #[test]
    fn test_describe_aes67() {
        let mut v = json!({
            "enabled": true, "name": "Den", "destination": "239.69.1.10:5004",
            "source": "10.0.0.5", "channels": 8, "latency_ms": 10.0, "in_use": true,
            "ptp": { "role": "following", "domain": 0, "grandmaster": "00-1D-C1-FF-FE-12-34-56",
                     "master_address": "10.0.0.2", "path_delay_us": 84.6 },
        });
        assert_eq!(
            describe_aes67(&v),
            "Den → 239.69.1.10:5004 from 10.0.0.5, 8 channels, 10 ms latency, in use\n\
             PTP domain 0: following 00-1D-C1-FF-FE-12-34-56 at 10.0.0.2, path delay 85 µs\n"
        );
        v["ptp"] = json!({ "role": "listening", "domain": 3 });
        v["in_use"] = json!(false);
        v["rtsp_url"] = json!("rtsp://10.0.0.5:8554/by-name/Den");
        assert!(describe_aes67(&v).ends_with(
            "10 ms latency\n\
             Description for RAVENNA equipment: rtsp://10.0.0.5:8554/by-name/Den\n\
             PTP domain 3: listening (no time yet, so nothing is sent)\n"
        ));
    }

    #[test]
    fn test_parse_route() {
        assert_eq!(
            parse_route("FL=null:8@0").unwrap(),
            json!({"speaker_id": "FL", "sink_id": "null:8", "channel": 0,
                   "trim_db": 0.0, "delay_ms": 0.0})
        );
        // Sink ids may contain colons and commas; options follow the channel.
        let r = parse_route("SL=cpal:hdmi:CARD=PCH,DEV=0@4,trim=-3,delay=1.5").unwrap();
        assert_eq!(r["sink_id"], "cpal:hdmi:CARD=PCH,DEV=0");
        assert_eq!(r["channel"], 4);
        assert_eq!(r["trim_db"], -3.0);
        assert_eq!(r["delay_ms"], 1.5);
    }

    #[test]
    fn test_parse_route_errors() {
        for bad in [
            "FL",
            "FL=null:8",
            "FL=null:8@x",
            "=null@0",
            "FL=@0",
            "FL=null@0,gain=3",
            "FL=null@0,trim",
            "FL=null@0,trim=loud",
        ] {
            assert!(parse_route(bad).is_err(), "{bad} should fail");
        }
    }

    #[test]
    fn test_parse_processing_values() {
        assert_eq!(parse_loudness("off").unwrap(), Value::Null);
        assert_eq!(parse_loudness("film_home").unwrap(), json!("film_home"));
        assert_eq!(
            parse_loudness("-18").unwrap(),
            json!({"custom": {"lufs": -18.0}})
        );
        assert!(parse_loudness("loud").is_err());
        assert_eq!(parse_drc("music").unwrap(), json!("music"));
        assert_eq!(parse_drc("off").unwrap(), Value::Null);
        assert!(parse_drc("max").is_err());
    }

    #[test]
    fn test_ears_in_words() {
        let about =
            json!({"name": "ARI, nh2", "directions": 1550, "lowest": -30.0, "highest": 80.0});
        assert_eq!(
            describe_ears(&about),
            "ARI, nh2: 1550 directions, from -30° to 80° up"
        );
        assert!(describe_ears(&Value::Null).starts_with("none"));
    }

    #[test]
    fn test_meter_bar() {
        assert_eq!(meter_bar(-120.0), format!("[{}]", " ".repeat(30)));
        assert_eq!(meter_bar(0.0), format!("[{}]", "#".repeat(30)));
        assert_eq!(meter_bar(-30.0).matches('#').count(), 15);
    }
}
