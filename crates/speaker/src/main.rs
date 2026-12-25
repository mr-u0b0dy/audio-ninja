// SPDX-License-Identifier: Apache-2.0

//! `audio-ninja-speaker`: plays one channel from an Audio Ninja daemon, or a
//! stereo or headphone mix of all of them, in time with every other speaker.
//!
//! ```text
//! audio-ninja-speaker                       # find the daemon over mDNS
//! audio-ninja-speaker --server 192.168.1.10 --id kitchen --name "Kitchen"
//! audio-ninja-speaker --mode binaural      # the whole room, on headphones
//! audio-ninja-speaker --list-outputs
//! ```
//!
//! The daemon must run with `--speaker-port` and `--timesync-port`. The
//! speaker shows up there as the output `rtp:<id>`.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::Parser;
use tracing::{info, warn};

use audio_ninja::listener::{ListenerRequest, RenderMode};
use audio_ninja::sink::{self, rtp};
use audio_ninja::speaker::{Speaker, SpeakerConfig, SpeakerStatus};

#[derive(Parser, Debug)]
#[command(name = "audio-ninja-speaker", version)]
#[command(about = "Audio Ninja network speaker: plays in sync with the daemon")]
struct Args {
    /// The daemon's speaker port, as HOST or HOST:PORT [default: found over
    /// mDNS; port 4850]
    #[arg(short, long, value_name = "HOST[:PORT]")]
    server: Option<String>,

    /// Stable id: the daemon lists this speaker as `rtp:<id>` [default:
    /// this machine's name]
    #[arg(long)]
    id: Option<String>,

    /// Name shown in the daemon [default: the id]
    #[arg(long)]
    name: Option<String>,

    /// Local output to play on, as listed by --list-outputs [default: the
    /// system's default output]
    #[arg(short, long, value_name = "ID")]
    output: Option<String>,

    /// What to play: channel:<speaker id> (like channel:FL), stereo_zone (a
    /// stereo mix of the whole layout) or binaural (the whole layout on
    /// headphones) [default: the channel the daemon wires to this speaker]
    #[arg(short, long, value_name = "MODE")]
    mode: Option<RenderMode>,

    /// Which way the listener faces, in degrees to the right of the layout's
    /// front, for stereo_zone and binaural
    #[arg(
        long,
        value_name = "DEGREES",
        default_value = "0",
        allow_hyphen_values = true,
        requires = "mode",
        value_parser = clap::value_parser!(i16).range(-360..=360)
    )]
    facing: i16,

    /// List local outputs and exit
    #[arg(long)]
    list_outputs: bool,

    /// Log status every this many seconds (0: never)
    #[arg(long, value_name = "SECONDS", default_value = "10")]
    status_every: u64,

    /// More detailed logs
    #[arg(short, long)]
    verbose: bool,
}

/// A speaker id from a machine name: letters, digits, `-`, `_` and `.`,
/// at most 64 characters.
fn id_from(name: &str) -> String {
    let id: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    if id.is_empty() {
        "speaker".into()
    } else {
        id
    }
}

fn host_name() -> Option<String> {
    ["HOSTNAME", "COMPUTERNAME"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .chain(std::fs::read_to_string("/etc/hostname").ok())
        .map(|h| h.trim().to_string())
        .find(|h| !h.is_empty())
}

/// `HOST`, `HOST:PORT`, `[V6]` or `[V6]:PORT`, with the default port added.
fn with_port(server: &str) -> String {
    let s = server.trim();
    let has_port = match s.rfind(':') {
        Some(i) if s.starts_with('[') => s[..i].ends_with(']'),
        Some(i) => !s[..i].contains(':'), // a bare IPv6 address has several
        None => false,
    };
    if has_port {
        s.to_string()
    } else if s.contains(':') && !s.starts_with('[') {
        format!("[{s}]:{}", rtp::DEFAULT_PORT)
    } else {
        format!("{s}:{}", rtp::DEFAULT_PORT)
    }
}

async fn resolve(server: &str) -> Result<SocketAddr> {
    let target = with_port(server);
    let mut addrs = tokio::net::lookup_host(target.as_str())
        .await
        .with_context(|| format!("cannot resolve {target}"))?;
    addrs
        .next()
        .with_context(|| format!("{target} has no address"))
}

/// Find a daemon over mDNS, asking again until one answers.
async fn discover() -> Result<SocketAddr> {
    info!("looking for an Audio Ninja daemon on the local network...");
    loop {
        let found = tokio::task::spawn_blocking(|| rtp::discover(Duration::from_secs(5)))
            .await?
            .context("mDNS is not available; pass --server")?;
        if let Some((addr, name)) = found {
            info!("found {name} at {addr}");
            return Ok(addr);
        }
        warn!(
            "no daemon found yet (it needs --speaker-port and --timesync-port); \
             still looking"
        );
    }
}

fn describe(s: &SpeakerStatus) -> String {
    let p = &s.playout;
    let mut parts = vec![if s.connected {
        "connected"
    } else {
        "not connected"
    }
    .to_string()];
    match (s.clock_synced, s.round_trip_ms) {
        (true, Some(rtt)) => parts.push(format!("clock in step (round trip {rtt:.1} ms)")),
        _ => parts.push("clock not in step yet".into()),
    }
    if p.playing {
        let err = p
            .sync_error_ms
            .map_or("?".into(), |e| format!("{e:+.2} ms"));
        let codec = p.codec.map_or(String::new(), |c| format!(" {c}"));
        let mode = s.mode.as_ref().map_or(String::new(), |m| format!(" {m}"));
        parts.push(format!("playing{mode}{codec}, timing {err}"));
    } else {
        parts.push("idle".into());
    }
    parts.push(format!(
        "{} packets, {} late, {} frames lost, {} underruns, {} corrections, {} frames slipped",
        p.packets, p.late_packets, p.lost_frames, p.underruns, p.corrections, p.slipped_frames
    ));
    if let Some(e) = &s.error {
        parts.push(format!("error: {e}"));
    }
    parts.join("; ")
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let level = if args.verbose { "debug" } else { "info" };
    tracing_subscriber::fmt()
        .with_env_filter(format!("audio_ninja_speaker={level},audio_ninja={level}"))
        .init();

    if args.list_outputs {
        for s in sink::list_sinks() {
            if s.kind == sink::SinkKind::LocalDevice || s.kind == sink::SinkKind::Null {
                let mark = if s.is_default { " (default)" } else { "" };
                println!("{}\t{}{}", s.id, s.name, mark);
            }
        }
        return Ok(());
    }

    let id = match args.id {
        Some(id) => id,
        None => id_from(&host_name().unwrap_or_default()),
    };
    let name = args.name.unwrap_or_else(|| id.clone());
    if let Some(out) = &args.output {
        if let Err(e) = sink::probe_sink(out) {
            bail!("{e}; see --list-outputs");
        }
    }
    let server = match &args.server {
        Some(s) => resolve(s).await?,
        None => discover().await?,
    };

    let speaker = Speaker::start(SpeakerConfig {
        server,
        id: id.clone(),
        name,
        output: args.output,
        request: args
            .mode
            .map(|mode| ListenerRequest::facing(mode, args.facing)),
    })
    .await?;
    info!(
        "speaker {id} started; the daemon lists it as {}{id}",
        rtp::PREFIX
    );

    let every = Duration::from_secs(args.status_every.max(1));
    let mut tick = tokio::time::interval(every);
    tick.tick().await;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tick.tick(), if args.status_every > 0 => info!("{}", describe(&speaker.status())),
        }
    }
    info!("stopping");
    speaker.stop().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_id_from_machine_names() {
        assert_eq!(id_from("pi-kitchen\n"), "pi-kitchen");
        assert_eq!(id_from("Living Room PC"), "Living-Room-PC");
        assert_eq!(id_from(""), "speaker");
        assert_eq!(id_from(&"x".repeat(80)).len(), 64);
        assert!(audio_ninja::speaker_proto::valid_id(&id_from("ä b/c")));
    }

    #[test]
    fn test_default_port() {
        assert_eq!(with_port("192.168.1.10"), "192.168.1.10:4850");
        assert_eq!(with_port("nas.local:5000"), "nas.local:5000");
        assert_eq!(with_port("::1"), "[::1]:4850");
        assert_eq!(with_port("[::1]"), "[::1]:4850");
        assert_eq!(with_port("[fe80::1]:6000"), "[fe80::1]:6000");
    }

    #[test]
    fn test_describe() {
        let mut s = SpeakerStatus::default();
        assert!(describe(&s).starts_with("not connected; clock not in step yet; idle"));
        s.connected = true;
        s.clock_synced = true;
        s.round_trip_ms = Some(0.84);
        s.playout.playing = true;
        s.playout.sync_error_ms = Some(-0.31);
        s.playout.packets = 100;
        let d = describe(&s);
        assert!(d.contains("clock in step (round trip 0.8 ms)"), "{d}");
        assert!(d.contains("playing, timing -0.31 ms"), "{d}");
        assert!(d.contains("100 packets"), "{d}");
        s.playout.codec = Some(sink::SinkCodec::Opus);
        assert!(describe(&s).contains("playing opus, timing"));
        s.mode = Some("binaural".into());
        assert!(describe(&s).contains("playing binaural opus, timing"));
    }

    #[test]
    fn test_modes_on_the_command_line() {
        let parse = |args: &[&str]| {
            Args::try_parse_from([&["audio-ninja-speaker"], args].concat())
                .map(|a| (a.mode, a.facing))
                .map_err(|e| e.to_string())
        };
        assert_eq!(parse(&[]), Ok((None, 0)));
        assert_eq!(
            parse(&["--mode", "channel:SL"]),
            Ok((Some(RenderMode::Channel("SL".into())), 0))
        );
        assert_eq!(
            parse(&["--mode", "binaural", "--facing", "-90"]),
            Ok((Some(RenderMode::Binaural), -90))
        );
        assert!(parse(&["--mode", "surround"])
            .unwrap_err()
            .contains("stereo_zone or binaural"));
        assert!(parse(&["--facing", "90"]).is_err(), "nothing to turn");
    }
}
