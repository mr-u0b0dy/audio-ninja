// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja CLI - Command-line interface for daemon control

// First, because its macros take the place of the standard ones below it.
#[macro_use]
mod output;

mod anti_noise;
mod auracast;
mod bass;
mod calibrate;
mod cast;
mod dlna;
#[cfg(test)]
mod docs;
mod layouts;
mod library;
mod mqtt;
mod positions;
mod queue;
mod receivers;
mod room_noise;
mod seat;
mod sendspin;
mod setup;
mod token;
mod tone;
mod tui;
mod updates;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde_json::Value;

#[derive(Parser, Debug)]
#[command(name = "audio-ninja")]
#[command(about = "Audio Ninja command-line interface", long_about = None)]
#[command(version)]
struct Args {
    /// Daemon API URL
    #[arg(short, long, default_value = "http://127.0.0.1:8080")]
    daemon: String,

    /// API token, needed when the daemon is on another computer
    /// [default: the daemon's token file, for a daemon on this computer]
    #[arg(long, env = "AUDIO_NINJA_TOKEN", hide_env_values = true)]
    token: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Show daemon status
    Status,

    /// Show daemon information
    Info,

    /// Interactive terminal UI dashboard
    Tui,

    /// Speaker management
    #[command(subcommand)]
    Speaker(SpeakerCommands),

    /// Layout configuration
    #[command(subcommand)]
    Layout(LayoutCommands),

    /// Transport control
    #[command(subcommand)]
    Transport(TransportCommands),

    /// Input device management
    #[command(subcommand)]
    Input(InputCommands),

    /// Output device management
    #[command(subcommand)]
    Output(OutputCommands),

    /// Calibration: measure the speakers with a microphone and correct them
    #[command(subcommand)]
    Calibration(calibrate::CalibrationCommands),

    /// Find out where the speakers stand, after a calibration
    #[command(subcommand)]
    Positions(positions::PositionCommands),

    /// Show statistics
    Stats,

    /// Measure speaker sync acoustically with a click track (works offline)
    #[command(subcommand)]
    MeasureSync(MeasureSyncCommands),

    /// Output sinks
    #[command(subcommand)]
    Sinks(setup::SinkCommands),

    /// Speaker-to-sink wiring, trims, delays and test tone
    #[command(subcommand)]
    Routing(setup::RoutingCommands),

    /// DLNA/UPnP renderers (Sonos included) as stereo zones
    #[command(subcommand)]
    Dlna(dlna::DlnaCommands),

    /// Google Cast speakers and speaker groups as stereo zones
    #[command(subcommand)]
    Cast(cast::CastCommands),

    /// Let phones, apps and music servers play to Audio Ninja (DLNA/UPnP,
    /// AirPlay 1, Snapcast, Sendspin)
    #[command(subcommand)]
    Receivers(receivers::ReceiverCommands),

    /// Sendspin players that Audio Ninja plays on, and pairing them
    #[command(subcommand)]
    Sendspin(sendspin::SendspinCommands),

    /// Broadcast to many Auracast speakers and earbuds at once (experimental,
    /// on Linux, in builds that have it)
    #[command(subcommand)]
    Auracast(auracast::AuracastCommands),

    /// Show Audio Ninja in Home Assistant, through an MQTT broker
    #[command(subcommand)]
    Mqtt(mqtt::MqttCommands),

    /// Music on the daemon's computer, and files sent to it
    #[command(subcommand)]
    Library(library::LibraryCommands),

    /// What plays one after another, shuffle and repeat
    #[command(subcommand)]
    Queue(queue::QueueCommands),

    /// Save the queue as a playlist, and play it again
    #[command(subcommand)]
    Playlist(queue::PlaylistCommands),

    /// Volume, loudness, DRC, headroom and binaural settings
    #[command(subcommand)]
    Processing(setup::ProcessingCommands),

    /// Bass, treble and equalizer, to your taste
    #[command(subcommand)]
    Tone(tone::ToneCommands),

    /// Bass management: small speakers, crossovers and the LFE gain
    #[command(subcommand)]
    Bass(bass::BassCommands),

    /// Centre the sound on where you sit, and save seats
    #[command(subcommand)]
    Seat(seat::SeatCommands),

    /// Play louder while the room is noisy, by a microphone in it
    #[command(subcommand)]
    RoomNoise(room_noise::RoomNoiseCommands),

    /// Less of a steady low hum at your seat, by playing its opposite
    /// (experimental, in builds that have it)
    #[command(subcommand)]
    AntiNoise(anti_noise::AntiNoiseCommands),

    /// Live levels per speaker (or per output channel)
    Levels {
        /// Keep refreshing until interrupted
        #[arg(long, short)]
        watch: bool,
    },

    /// Output latency budget and timeline error
    Latency,

    /// Show or set the playback volume in dB (-80 is silent, 0 is full)
    Volume {
        /// New volume, e.g. -12; `mute` for silence. Omit to show it.
        #[arg(allow_hyphen_values = true)]
        db: Option<String>,
    },

    /// Measure a file's loudness (ITU-R BS.1770); works without a daemon
    Loudness {
        /// Audio file (WAV, FLAC, ...)
        file: std::path::PathBuf,
        /// Also show the gain to reach this target: television,
        /// streaming_music, film_theatrical, film_home or a LUFS value
        #[arg(long, allow_hyphen_values = true)]
        target: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },

    /// The AES67 stream, its PTP clock and SDP
    Aes67 {
        /// Print JSON
        #[arg(long)]
        json: bool,
        /// Print only the SDP, to give to a receiver
        #[arg(long, conflicts_with = "json")]
        sdp: bool,
    },

    /// The stored setup and where the daemon keeps it
    Config {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },

    /// Whether a newer version is out, and how to get it
    #[command(subcommand)]
    Updates(updates::UpdateCommands),

    /// The API token other devices need to reach the daemon
    #[command(subcommand)]
    Token(token::TokenCommands),
}

/// Click-track settings shared by `generate` and `analyze`; both must match.
#[derive(clap::Args, Debug, Clone, Copy)]
struct ClickTrackArgs {
    /// Number of channels (speakers) in the track
    #[arg(long, default_value = "2")]
    channels: usize,
    /// Time between consecutive clicks, in ms; offsets must be under half
    #[arg(long, default_value = "500")]
    spacing_ms: f64,
    /// How many times each channel clicks
    #[arg(long, default_value = "8")]
    rounds: usize,
}

impl ClickTrackArgs {
    fn track(&self, sample_rate: u32) -> audio_ninja::measure::ClickTrack {
        audio_ninja::measure::ClickTrack {
            spacing_s: self.spacing_ms / 1000.0,
            rounds: self.rounds,
            ..audio_ninja::measure::ClickTrack::new(sample_rate, self.channels)
        }
    }
}

#[derive(Subcommand, Debug)]
enum MeasureSyncCommands {
    /// Write a click-track WAV in which each channel clicks in turn
    Generate {
        /// Output WAV file
        output: std::path::PathBuf,
        #[command(flatten)]
        track: ClickTrackArgs,
        /// Sample rate of the track
        #[arg(long, default_value = "48000")]
        rate: u32,
    },
    /// Report each channel's offset from channel 0 in a recording of the track
    Analyze {
        /// Recording WAV file (start recording before playback)
        recording: std::path::PathBuf,
        #[command(flatten)]
        track: ClickTrackArgs,
        /// Channel of the recording to analyse
        #[arg(long, default_value = "0")]
        input_channel: usize,
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
enum SpeakerCommands {
    /// List the speakers on the network
    List,

    /// Show how network speakers join
    Discover,

    /// Show one speaker
    Get {
        /// Its id, as in `speaker list`, such as rtp:kitchen
        id: String,
    },

    /// Say how a speaker leaves the list
    Remove {
        /// Its id, as in `speaker list`
        id: String,
    },

    /// Show how the output to a speaker is doing
    Stats {
        /// Its id, as in `speaker list`
        id: String,
    },
}

#[derive(Subcommand, Debug)]
enum LayoutCommands {
    /// Show current layout
    Get,

    /// Set layout from preset
    Set {
        /// Layout preset (stereo, 5.1, …; see `layout presets`)
        preset: String,
    },

    #[command(flatten)]
    Saved(layouts::SavedLayoutCommands),
}

#[derive(Subcommand, Debug)]
enum TransportCommands {
    /// Start playback
    Play,

    /// Pause playback
    Pause,

    /// Stop playback
    Stop,

    /// Show transport status
    Status,

    /// Load audio file for playback
    LoadFile {
        /// The file; a full path if the daemon is on another computer
        file_path: String,

        /// IAMF files: the mix presentation to play (an id from the load
        /// response) instead of the one that fits your speakers best
        #[arg(long, value_name = "ID")]
        mix: Option<u32>,
    },

    /// Play a live input (line in, a microphone, or what the computer plays)
    /// instead of a file; then `transport play`
    LoadInput {
        /// An id from `input list` (input_N) or a device name, or `system` for
        /// what the computer plays; default: the selected input, else the
        /// system default
        #[arg(long)]
        device: Option<String>,
        /// Capture rate (default: 48000, else 44100)
        #[arg(long)]
        rate: Option<u32>,
    },

    /// Jump to a position, in frames from the start
    Seek {
        /// Position in frames (sample rate × seconds)
        frames: u64,
    },

    /// Check what kind of thing is loaded: the mode follows it and can't be set
    Mode {
        /// file, or stream for a live input, a web address or a receiver
        mode: String,
    },
}

#[derive(Subcommand, Debug)]
enum InputCommands {
    /// List all input devices
    List,

    /// Select input source (system audio or external device)
    Select {
        /// An id or name from `input list`; `system` is what the computer plays
        source_id: String,
    },

    /// Show current input status
    Status,

    /// Show whether what the computer plays can be captured, and how
    System,

    /// Take background noise out of a microphone or line in
    Noise {
        /// `light` takes out steady noise. `strong` leaves only voices: music
        /// goes too
        #[arg(value_parser = ["off", "light", "strong"])]
        level: String,
        /// An id or name from `input list` [default: the input that plays]
        #[arg(long)]
        device: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum OutputCommands {
    /// List all output devices
    List,

    /// Select output device (speaker or headphones)
    Select {
        /// An id from `output list`
        device_id: String,
    },

    /// Show current output status
    Status,
}

/// The JSON body of a response, or an error carrying the daemon's message.
async fn read_response(response: reqwest::Response) -> Result<Value> {
    let text = read_text(response).await?;
    Ok(parse_body(text))
}

fn parse_body(text: String) -> Value {
    if text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }
}

/// The body as sent, or the daemon's error message.
async fn read_text(response: reqwest::Response) -> Result<String> {
    let status = response.status();
    let text = response.text().await.context("Failed to read response")?;
    if status == reqwest::StatusCode::UNAUTHORIZED {
        anyhow::bail!(
            "the daemon needs its API token: pass --token or set AUDIO_NINJA_TOKEN \
             (run `audio-ninja token show` on the daemon computer to see it) ({status})"
        );
    }
    if !status.is_success() {
        match parse_body(text).get("error").and_then(Value::as_str) {
            Some(msg) => anyhow::bail!("{msg} ({status})"),
            None => anyhow::bail!("Request failed with status: {status}"),
        }
    }
    Ok(text)
}

/// reqwest makes no client on a system without any certificates (a small one
/// that lacks `ca-certificates`). Then it is one that trusts nobody: the
/// daemon speaks plain HTTP, and only an `https` address needs them.
fn http_client() -> reqwest::Client {
    let builder = reqwest::Client::builder;
    builder()
        .build()
        .or_else(|_| builder().tls_certs_only([]).build())
        .expect("a client that needs nothing from the system")
}

pub(crate) struct ApiClient {
    base_url: String,
    client: reqwest::Client,
    /// Sent as `Authorization: Bearer` with every request.
    token: Option<String>,
}

impl ApiClient {
    fn new(base_url: String, token: Option<String>) -> Self {
        Self {
            base_url,
            client: http_client(),
            token,
        }
    }

    fn authorized(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let response = self
            .authorized(self.client.get(&url))
            .send()
            .await
            .context("Failed to send request")?;

        read_response(response).await
    }

    /// GET a body that is passed on as it is, like a file.
    async fn get_text(&self, path: &str) -> Result<String> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let response = self
            .authorized(self.client.get(&url))
            .send()
            .await
            .context("Failed to send request")?;

        read_text(response).await
    }

    async fn put(&self, path: &str, body: Value) -> Result<Value> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let response = self
            .authorized(self.client.put(&url))
            .json(&body)
            .send()
            .await
            .context("Failed to send request")?;

        read_response(response).await
    }

    /// POST, returning the response body (`null` if it is empty).
    async fn post(&self, path: &str, body: Option<Value>) -> Result<Value> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let mut request = self.authorized(self.client.post(&url));

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request.send().await.context("Failed to send request")?;
        read_response(response).await
    }

    async fn delete(&self, path: &str) -> Result<()> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let response = self
            .authorized(self.client.delete(&url))
            .send()
            .await
            .context("Failed to send request")?;

        read_response(response).await.map(|_| ())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let token = token::resolve(args.token.clone(), &args.daemon);
    let client = ApiClient::new(args.daemon.clone(), token.clone());

    match args.command {
        Commands::Tui => {
            run_tui(args.daemon, token).await?;
        }

        Commands::Status => {
            let status = client.get("/status").await?;
            println!("{}", serde_json::to_string_pretty(&status)?);
            updates::mention(&client).await;
        }

        Commands::Info => {
            let info = client.get("/info").await?;
            println!("{}", serde_json::to_string_pretty(&info)?);
        }

        Commands::Speaker(cmd) => match cmd {
            SpeakerCommands::List => {
                let speakers = client.get("/speakers").await?;
                println!("{}", serde_json::to_string_pretty(&speakers)?);
            }

            SpeakerCommands::Discover => {
                println!("Network speakers join by themselves once they are running.");
                println!("To see who is there, run: audio-ninja speaker list");
            }

            SpeakerCommands::Get { id } => {
                let speaker = client
                    .get(&format!("/speakers/{}", calibrate::encode(&id)))
                    .await?;
                println!("{}", serde_json::to_string_pretty(&speaker)?);
            }

            SpeakerCommands::Remove { id } => {
                client
                    .delete(&format!("/speakers/{}", calibrate::encode(&id)))
                    .await?;
                println!("Speaker {} removed", id);
            }

            SpeakerCommands::Stats { id } => {
                let stats = client
                    .get(&format!("/speakers/{}/stats", calibrate::encode(&id)))
                    .await?;
                println!("{}", serde_json::to_string_pretty(&stats)?);
            }
        },

        Commands::Layout(cmd) => match cmd {
            LayoutCommands::Get => {
                let layout = client.get("/layout").await?;
                println!("{}", serde_json::to_string_pretty(&layout)?);
            }

            LayoutCommands::Set { preset } => {
                let body = serde_json::json!({ "preset": preset });
                client.post("/layout", Some(body)).await?;
                println!("Layout set to {}", preset);
            }

            LayoutCommands::Saved(cmd) => layouts::run(&client, cmd).await?,
        },

        Commands::Transport(cmd) => match cmd {
            TransportCommands::Play => {
                client.post("/transport/play", None).await?;
                println!("Playback started");
            }

            TransportCommands::Pause => {
                client.post("/transport/pause", None).await?;
                println!("Playback paused");
            }

            TransportCommands::Stop => {
                client.post("/transport/stop", None).await?;
                println!("Playback stopped");
            }

            TransportCommands::Status => {
                let status = client.get("/transport/status").await?;
                println!("{}", serde_json::to_string_pretty(&status)?);
            }

            TransportCommands::LoadFile { file_path, mix } => {
                // The daemon has a working folder of its own. What isn't here
                // may be on the daemon's computer.
                let local = std::path::Path::new(&file_path);
                let full = local.exists().then(|| std::path::absolute(local));
                let sent = match full {
                    Some(Ok(path)) => path.to_string_lossy().into_owned(),
                    _ => file_path.clone(),
                };
                let mut body = serde_json::json!({ "file_path": sent });
                if let Some(id) = mix {
                    body["mix_presentation_id"] = id.into();
                }
                let r = client.post("/transport/load-file", Some(body)).await?;
                println!("Audio file loaded: {}", file_path);
                print!("{}", iamf_summary(&r["iamf"]));
            }

            TransportCommands::LoadInput { device, rate } => {
                let body = serde_json::json!({ "device": device, "sample_rate": rate });
                let r = client.post("/transport/load-input", Some(body)).await?;
                println!(
                    "Live input loaded: {} ({} Hz, {} ch); run `audio-ninja transport play`",
                    r["device"].as_str().unwrap_or("input"),
                    r["sample_rate"],
                    r["channels"]
                );
                if device.as_deref() == Some("system") {
                    let system = client.get("/input/system").await?;
                    println!("{}", system["guidance"].as_str().unwrap_or_default());
                }
            }

            TransportCommands::Seek { frames } => {
                let body = serde_json::json!({ "position": frames });
                client.post("/transport/seek", Some(body)).await?;
                println!("Seeked to frame {}", frames);
            }

            TransportCommands::Mode { mode } => {
                let body = serde_json::json!({ "mode": mode });
                client.post("/transport/mode", Some(body)).await?;
                println!("The transport mode is {mode}");
            }
        },

        Commands::Input(cmd) => match cmd {
            InputCommands::List => {
                let devices = client.get("/input/devices").await?;
                println!("{}", serde_json::to_string_pretty(&devices)?);
            }

            InputCommands::Select { source_id } => {
                let body = serde_json::json!({ "source_id": source_id });
                client.post("/input/select", Some(body)).await?;
                println!("Input source selected: {}", source_id);
            }

            InputCommands::Status => {
                let status = client.get("/input/status").await?;
                println!("{}", serde_json::to_string_pretty(&status)?);
            }

            InputCommands::System => {
                let system = client.get("/input/system").await?;
                let answer = match system["device"].as_str() {
                    Some(device) => format!("Available, through “{device}”."),
                    None => "Not available.".into(),
                };
                println!(
                    "{answer}\n{}",
                    system["guidance"].as_str().unwrap_or_default()
                );
            }

            InputCommands::Noise { level, device } => {
                let body = serde_json::json!({ "level": level, "device": device });
                let r = client.post("/input/noise-reduction", Some(body)).await?;
                println!(
                    "Noise reduction for {}: {level}{}",
                    r["device"].as_str().unwrap_or("the input"),
                    match r["playing"].as_bool() {
                        Some(true) => "",
                        _ => ", from the next time it plays",
                    }
                );
            }
        },

        Commands::Output(cmd) => match cmd {
            OutputCommands::List => {
                let devices = client.get("/output/devices").await?;
                println!("{}", serde_json::to_string_pretty(&devices)?);
            }

            OutputCommands::Select { device_id } => {
                let body = serde_json::json!({ "device_id": device_id });
                client.post("/output/select", Some(body)).await?;
                println!("Output device selected: {}", device_id);
            }

            OutputCommands::Status => {
                let status = client.get("/output/status").await?;
                println!("{}", serde_json::to_string_pretty(&status)?);
            }
        },

        Commands::Calibration(cmd) => calibrate::run(&client, cmd).await?,

        Commands::Positions(cmd) => positions::run(&client, cmd).await?,

        Commands::Stats => {
            let stats = client.get("/stats").await?;
            println!("{}", serde_json::to_string_pretty(&stats)?);
        }

        Commands::MeasureSync(cmd) => measure_sync(cmd)?,
        Commands::Volume { db } => setup::volume(&client, db.as_deref()).await?,
        Commands::Loudness { file, target, json } => {
            setup::loudness_file(&file, target.as_deref(), json)?
        }
        Commands::Sinks(cmd) => setup::sinks(&client, cmd).await?,
        Commands::Routing(cmd) => setup::routing(&client, cmd).await?,
        Commands::Dlna(cmd) => dlna::dlna(&client, cmd).await?,
        Commands::Cast(cmd) => cast::cast(&client, cmd).await?,
        Commands::Receivers(cmd) => receivers::receivers(&client, cmd).await?,
        Commands::Sendspin(cmd) => sendspin::sendspin(&client, cmd).await?,
        Commands::Auracast(cmd) => auracast::run(&client, cmd).await?,
        Commands::Mqtt(cmd) => mqtt::run(&client, cmd).await?,

        Commands::Updates(cmd) => updates::run(&client, cmd).await?,
        Commands::Library(cmd) => library::run(&client, cmd).await?,
        Commands::Queue(cmd) => queue::run(&client, cmd).await?,
        Commands::Playlist(cmd) => queue::playlists(&client, cmd).await?,
        Commands::Processing(cmd) => setup::processing(&client, cmd).await?,
        Commands::Tone(cmd) => tone::run(&client, cmd).await?,
        Commands::Bass(cmd) => bass::bass(&client, cmd).await?,
        Commands::Seat(cmd) => seat::seat(&client, cmd).await?,
        Commands::AntiNoise(cmd) => anti_noise::run(&client, cmd).await?,
        Commands::RoomNoise(cmd) => room_noise::room_noise(&client, cmd).await?,
        Commands::Levels { watch } => setup::levels(&client, watch).await?,
        Commands::Latency => setup::latency(&client).await?,
        Commands::Aes67 { json, sdp } => setup::aes67(&client, json, sdp).await?,
        Commands::Config { json } => setup::config(&client, json).await?,
        Commands::Token(cmd) => token::run(&client, cmd).await?,
    }

    Ok(())
}

/// How an IAMF file is played, and the mixes to choose from; empty for any
/// other file.
fn iamf_summary(iamf: &Value) -> String {
    let Some(mixes) = iamf["mix_presentations"].as_array() else {
        return String::new();
    };
    let playing = &iamf["mix_presentation_id"];
    let mut out = format!(
        "IAMF, rendered to {}\n",
        iamf["layout"].as_str().unwrap_or("?")
    );
    if mixes.len() > 1 {
        for m in mixes {
            out.push_str(&format!(
                "  mix {} {}{}\n",
                m["id"],
                m["names"][0]["name"].as_str().unwrap_or("(no name)"),
                if m["id"] == *playing {
                    " (playing)"
                } else {
                    ""
                }
            ));
        }
        out.push_str("Choose one with --mix <ID>\n");
    }
    out
}

async fn run_tui(base_url: String, token: Option<String>) -> Result<()> {
    use crossterm::{
        execute,
        terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    };
    use ratatui::prelude::*;

    let mut stdout = std::io::stdout();
    enable_raw_mode()?;
    execute!(stdout, EnterAlternateScreen)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let client = ApiClient::new(base_url.clone(), token.clone());
    let mut app = tui::App::new();
    tui::load::all(&mut app, &client).await;

    // Live updates; poll only while the event stream is down.
    let mut events = tui::events::spawn(&base_url, token);
    let mut last_poll = std::time::Instant::now();
    let mut shown = app.current_screen;

    let result = loop {
        terminal.draw(|f| {
            tui::ui::draw(f, &app);
        })?;

        if app.current_screen != shown {
            shown = app.current_screen;
            tui::load::devices(&mut app, &client).await;
            continue;
        }

        match tui::handler::handle_input(&mut app) {
            tui::handler::Action::None => {}
            tui::handler::Action::Refresh => {
                tui::load::all(&mut app, &client).await;
                tui::load::devices(&mut app, &client).await;
            }
            tui::handler::Action::Post { path, body, done } => {
                match client.post(path, body).await {
                    Ok(_) => app.notice = Some(done.into()),
                    Err(e) => app.set_error(format!("{e:#}")),
                }
                tui::load::changing(&mut app, &client).await;
                tui::load::devices(&mut app, &client).await;
            }
        }

        if !app.running {
            break Ok(());
        }

        let mut refetch = tui::events::Refetch::default();
        while let Ok(update) = events.try_recv() {
            match update {
                tui::events::Update::Connected(live) => {
                    app.events_live = live;
                    // Catch up on anything missed while it was down.
                    refetch.speakers |= live;
                    refetch.outputs |= live;
                }
                tui::events::Update::Event(ev) => {
                    let r = tui::events::apply(&mut app, &ev);
                    refetch.speakers |= r.speakers;
                    refetch.outputs |= r.outputs;
                }
            }
        }
        if refetch.speakers {
            tui::load::speakers(&mut app, &client).await;
        }
        if refetch.outputs {
            tui::load::devices(&mut app, &client).await;
        }
        if !app.events_live && last_poll.elapsed() >= std::time::Duration::from_secs(2) {
            last_poll = std::time::Instant::now();
            tui::load::changing(&mut app, &client).await;
        }
    };

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

fn measure_sync(cmd: MeasureSyncCommands) -> Result<()> {
    match cmd {
        MeasureSyncCommands::Generate {
            output,
            track,
            rate,
        } => {
            let track = track.track(rate);
            let spec = hound::WavSpec {
                channels: track.channels as u16,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut w = hound::WavWriter::create(&output, spec)?;
            for s in track.render() {
                w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
            }
            w.finalize()?;
            println!(
                "Wrote {} ({} channels, {:.1} s). Start recording, then play it.",
                output.display(),
                track.channels,
                track.duration_s()
            );
        }
        MeasureSyncCommands::Analyze {
            recording,
            track,
            input_channel,
            json,
        } => {
            let (samples, rate) = read_wav_channel(&recording, input_channel)?;
            let report = audio_ninja::measure::analyze(&samples, rate, &track.track(rate))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Found {} of {} clicks\n",
                    report.clicks_found, report.clicks_expected
                );
                println!(
                    "{:>7}  {:>11}  {:>10}  {:>6}",
                    "channel", "offset (ms)", "spread (ms)", "rounds"
                );
                for ch in &report.channels {
                    if ch.rounds == 0 {
                        println!(
                            "{:>7}  {:>11}  {:>10}  {:>6}",
                            ch.channel, "not heard", "-", 0
                        );
                    } else {
                        println!(
                            "{:>7}  {:>+11.3}  {:>10.3}  {:>6}",
                            ch.channel, ch.offset_ms, ch.spread_ms, ch.rounds
                        );
                    }
                }
                println!("\nPositive offsets arrive after channel 0; they include distance to the mic (2.9 ms/m).");
            }
        }
    }
    Ok(())
}

/// One channel of a WAV file as f32, with its sample rate.
fn read_wav_channel(path: &std::path::Path, channel: usize) -> Result<(Vec<f32>, u32)> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    let channels = spec.channels as usize;
    anyhow::ensure!(
        channel < channels,
        "the recording has {channels} channel(s); --input-channel {channel} is out of range"
    );
    let all: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()?
        }
    };
    let samples = all.chunks(channels).map(|f| f[channel]).collect();
    Ok((samples, spec.sample_rate))
}

#[cfg(test)]
mod iamf_tests {
    use super::iamf_summary;
    use serde_json::{json, Value};

    #[test]
    fn mixes_are_listed_only_when_there_is_a_choice() {
        assert_eq!(iamf_summary(&Value::Null), "");
        let mix = |id, name| json!({ "id": id, "names": [{ "language": "en", "name": name }] });
        let one = json!({
            "layout": "5.1",
            "mix_presentation_id": 3,
            "mix_presentations": [mix(3, "Film")],
        });
        assert_eq!(iamf_summary(&one), "IAMF, rendered to 5.1\n");
        let two = json!({
            "layout": "7.1.4",
            "mix_presentation_id": 4,
            "mix_presentations": [mix(3, "Film"), { "id": 4, "names": [] }],
        });
        assert_eq!(
            iamf_summary(&two),
            "IAMF, rendered to 7.1.4\n  mix 3 Film\n  mix 4 (no name) (playing)\nChoose one with --mix <ID>\n"
        );
    }
}
