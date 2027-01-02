// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja Daemon - Background service for audio engine
//!
//! This daemon runs the core audio engine as a system service and exposes
//! a REST API for control and monitoring, which the app and the CLI use. It also
//! serves the app to browsers.

#[cfg(test)]
mod docs;

use anyhow::Result;
use axum::{
    routing::{delete, get, post, put},
    Router,
};
use clap::Parser;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tracing::info;

use audio_ninja::ptp::{PtpClock, PtpConfig, PtpMode};
use audio_ninja::receiver::announce::Announcement;
use audio_ninja::sink::{aes67, rtp, sendspin, snapcast};
use audio_ninja::system_audio;

use audio_ninja_daemon::{
    anti_noise, api, auracast,
    auth::{self, ApiAuth, TokenFile, TokenSource},
    bass, batteries, cast, dlna, ears, events, inputs, layouts, library, mqtt, netstream,
    now_playing,
    origin_guard::AllowedOrigins,
    outputs,
    pairing::{self, host_name},
    persist::ConfigStore,
    phone_mic, placement,
    processing::ProcessingConfig,
    queue, receivers, room_noise, saved_playlists, seats, sendspin_players, simulated_mic,
    speakers, streams, ui, updates, AppState, OutputKind,
};

#[derive(Parser, Debug)]
#[command(name = "audio-ninja-daemon")]
#[command(about = "Audio Ninja background engine daemon", long_about = None)]
struct Args {
    /// HTTP API port [default: 8080, or `port` under `[api]` in the setup
    /// file]
    #[arg(short, long)]
    port: Option<u16>,

    /// Address the HTTP API listens on [default: 127.0.0.1, or `bind` under
    /// `[api]` in the setup file]. Any address other than loopback (e.g.
    /// 0.0.0.0) lets other devices in, and they need the API token.
    #[arg(short, long)]
    bind: Option<String>,

    /// Ask for the API token from this computer too, not just from other
    /// devices (use it behind a reverse proxy on the same machine)
    #[arg(long)]
    require_token_for_loopback: bool,

    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Another browser origin allowed to call the API, besides the app
    /// (repeatable), e.g. `--allow-origin https://music.example.com` for a
    /// reverse proxy
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    allow_origins: Vec<String>,

    /// Audio output: `auto` (default device, or null if there is none),
    /// `cpal` (default device, required) or `null` (discard at real-time pace)
    #[arg(long, value_enum, default_value = "auto")]
    output: OutputKind,

    /// Answer clock-sync requests from network speakers on this UDP port
    /// (on the bind address, or on --speaker-bind when network speakers
    /// are on). Off unless given.
    #[arg(long, value_name = "PORT")]
    timesync_port: Option<u16>,

    /// Accept Audio Ninja network speakers (`audio-ninja-speaker`) on this
    /// UDP port (usually 4850): each becomes a one-channel output. Needs
    /// --timesync-port. Off unless given.
    #[arg(long, value_name = "PORT", requires = "timesync_port")]
    speaker_port: Option<u16>,

    /// Address network speakers reach the speaker port and time sync on
    #[arg(long, value_name = "ADDR", default_value = "0.0.0.0")]
    speaker_bind: String,

    /// Act as a Snapcast server on this TCP port (usually 1704): every
    /// snapclient that connects becomes a one-channel output. Off unless given.
    #[arg(long, value_name = "PORT")]
    snapcast_port: Option<u16>,

    /// Address the Snapcast server listens on
    #[arg(long, value_name = "ADDR", default_value = "0.0.0.0")]
    snapcast_bind: String,

    /// Act as a Sendspin server for players on this TCP port (usually 8927):
    /// players connect to it, and players announced on the network are
    /// connected to. Each becomes a one-channel output. Off unless given.
    #[arg(long, value_name = "PORT")]
    sendspin_port: Option<u16>,

    /// Address the Sendspin server listens on
    #[arg(long, value_name = "ADDR", default_value = "0.0.0.0")]
    sendspin_bind: String,

    /// Send an AES67 stream to this multicast group (e.g. 239.69.1.10:5004).
    /// The stream is the output `aes67`. Off unless given.
    #[arg(long, value_name = "ADDR:PORT")]
    aes67_dest: Option<SocketAddr>,

    /// Channels in the AES67 stream (1-8)
    #[arg(long, value_name = "N", default_value_t = 2)]
    aes67_channels: usize,

    /// Name receivers show for the AES67 stream
    #[arg(long, value_name = "NAME", default_value = "Audio Ninja")]
    aes67_name: String,

    /// This machine's address on the audio network [default: the route to
    /// --aes67-dest]
    #[arg(long, value_name = "IPV4")]
    aes67_source: Option<std::net::Ipv4Addr>,

    /// Latency (link offset) the AES67 receivers are set to, in ms
    #[arg(long, value_name = "MS", default_value_t = 10)]
    aes67_latency_ms: u32,

    /// PTP role: auto (lead unless a better grandmaster is present), lead,
    /// or follow
    #[arg(long, value_name = "MODE", default_value = "auto")]
    aes67_ptp: PtpMode,

    /// PTP domain
    #[arg(long, value_name = "N", default_value_t = 0)]
    aes67_ptp_domain: u8,

    /// Multicast TTL of the AES67 stream
    #[arg(long, value_name = "N", default_value_t = 32)]
    aes67_ttl: u32,

    /// TCP port on which RAVENNA equipment reads the description of the AES67
    /// stream (RTSP). 0 turns it off.
    #[arg(long, value_name = "PORT", default_value_t = aes67::ravenna::DEFAULT_RTSP_PORT)]
    aes67_rtsp_port: u16,

    /// Don't announce the AES67 stream with SAP
    #[arg(long)]
    no_sap: bool,

    /// Don't use mDNS: no announcements (this daemon for the Android app,
    /// Snapcast, speaker port, Sendspin, the AES67 stream for RAVENNA, the
    /// AirPlay and Sendspin receivers)
    /// and no search for Sendspin players or a Snapcast server to play from
    #[arg(long)]
    no_mdns: bool,

    /// File the setup (layout, routing, default sink, processing) is kept
    /// in [default: <config dir>/audio-ninja/daemon.toml]
    #[arg(long, value_name = "FILE", conflicts_with = "no_config")]
    config: Option<std::path::PathBuf>,

    /// Neither read nor save the setup
    #[arg(long)]
    no_config: bool,

    /// Serve an HTTP audio stream named NAME (the stereo-zone sink
    /// `http:NAME`, at /stream/http:NAME.wav|.l16|.flac). Repeatable; streams
    /// made through the API are saved in the setup instead
    #[arg(long = "http-stream", value_name = "NAME")]
    http_streams: Vec<String>,

    /// Don't search for DLNA/UPnP renderers (Sonos included) with SSDP.
    /// Renderers saved in the setup are still known
    #[arg(long)]
    no_dlna_search: bool,

    /// Don't look for Google Cast devices and speaker groups with mDNS.
    /// Devices saved in the setup are still known
    #[arg(long)]
    no_cast_search: bool,

    /// Don't ask GitHub once a day whether a newer version is out. Asking on
    /// demand still works
    #[arg(long)]
    no_update_check: bool,

    /// Where to ask for releases in place of GitHub, for tests
    #[arg(long, hide = true, default_value = updates::GITHUB)]
    updates_url: String,

    /// Calibrate with a simulated microphone that hears the outputs, for the
    /// app's end-to-end tests
    #[arg(long, hide = true)]
    simulated_mic: bool,
}

/// Start the Snapcast server and, unless turned off, announce it.
async fn start_snapcast(
    state: &AppState,
    args: &Args,
    port: u16,
) -> Result<Option<snapcast::Advertisement>> {
    let addr: SocketAddr = format!("{}:{}", args.snapcast_bind, port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let clock: Arc<dyn audio_ninja::clock::Clock> = state.engine.read().await.audio().clock();
    let server = snapcast::SnapcastServer::new(clock);
    if snapcast::install(server.clone()).is_err() {
        anyhow::bail!("the Snapcast server is already running");
    }
    info!("Snapcast server on tcp://{}", addr);
    tokio::spawn(async move {
        if let Err(e) = server.serve(listener).await {
            tracing::error!("Snapcast server stopped: {e}");
        }
    });
    if args.no_mdns {
        return Ok(None);
    }
    match snapcast::advertise(port, &format!("Audio Ninja on {}", host_name())) {
        Ok(ad) => Ok(Some(ad)),
        Err(e) => {
            tracing::warn!("could not announce the Snapcast server over mDNS: {e}");
            Ok(None)
        }
    }
}

/// Accept network speakers and, unless turned off, announce the port.
fn start_speakers(
    clock: Arc<dyn audio_ninja::clock::Clock>,
    args: &Args,
    port: u16,
    timesync_port: u16,
) -> Result<Option<rtp::Advertisement>> {
    let addr: SocketAddr = format!("{}:{}", args.speaker_bind, port).parse()?;
    let server = rtp::RtpServer::bind(addr, clock, timesync_port)?;
    if rtp::install(server.clone()).is_err() {
        anyhow::bail!("the network speaker server is already running");
    }
    info!("Network speakers on udp://{}", addr);
    tokio::spawn(async move {
        if let Err(e) = server.serve().await {
            tracing::error!("network speaker server stopped: {e}");
        }
    });
    if args.no_mdns {
        return Ok(None);
    }
    match rtp::advertise(port, &format!("Audio Ninja on {}", host_name())) {
        Ok(ad) => Ok(Some(ad)),
        Err(e) => {
            tracing::warn!("could not announce the speaker port over mDNS: {e}");
            Ok(None)
        }
    }
}

/// Start the Sendspin server and, unless mDNS is off, announce it and
/// look for players.
async fn start_sendspin(
    clock: Arc<dyn audio_ninja::clock::Clock>,
    args: &Args,
    port: u16,
    key_file: Option<std::path::PathBuf>,
) -> Result<Option<sendspin::Advertisement>> {
    let pairings = key_file
        .as_ref()
        .map(|p| p.with_file_name("sendspin-pairings"));
    let trust = sendspin::trust::TrustStore::open(pairings.clone()).map_err(|e| {
        let file = pairings.unwrap_or_default();
        anyhow::anyhow!("Sendspin pairings {}: {e}", file.display())
    })?;
    let identity = match &key_file {
        Some(path) => sendspin::Identity::load_or_create(path)
            .map_err(|e| anyhow::anyhow!("Sendspin key {}: {e}", path.display()))?,
        None => {
            tracing::warn!(
                "Sendspin identity is not saved (--no-config): players see a new server each start"
            );
            sendspin::Identity::generate()
        }
    };
    let addr: SocketAddr = format!("{}:{}", args.sendspin_bind, port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let name = format!("Audio Ninja on {}", host_name());
    let server = sendspin::SendspinServer::with_trust(clock, identity, &name, Arc::new(trust));
    if sendspin::install(server.clone()).is_err() {
        anyhow::bail!("the Sendspin server is already running");
    }
    info!(
        "Sendspin server on ws://{}{} (id {})",
        addr,
        sendspin::PATH,
        server.server_id()
    );
    tokio::spawn(server.clone().serve(listener));
    if args.no_mdns {
        return Ok(None);
    }
    tokio::spawn(async move {
        if let Err(e) = server.discover_players().await {
            tracing::warn!("cannot look for Sendspin players over mDNS: {e}");
        }
    });
    match sendspin::advertise(port, &name) {
        Ok(ad) => Ok(Some(ad)),
        Err(e) => {
            tracing::warn!("could not announce the Sendspin server over mDNS: {e}");
            Ok(None)
        }
    }
}

/// The announcements of the AES67 stream.
struct Aes67Announced {
    stream: Arc<aes67::Aes67Stream>,
    /// Over mDNS, for RAVENNA; says goodbye when dropped.
    mdns: Option<Announcement>,
}

impl Aes67Announced {
    /// Take them back, so that receivers drop the stream.
    fn withdraw(self) {
        self.stream.withdraw();
        drop(self.mdns);
    }
}

/// Start PTP and the AES67 stream, and announce it with SAP and to RAVENNA
/// equipment unless told not to.
async fn start_aes67(
    clock: Arc<dyn audio_ninja::clock::Clock>,
    args: &Args,
    dest: SocketAddr,
) -> Result<Aes67Announced> {
    let source = match args.aes67_source {
        Some(ip) => ip,
        None => aes67::route_source(dest).map_err(|e| {
            anyhow::anyhow!("AES67: cannot find this machine's address ({e}); give --aes67-source")
        })?,
    };
    let ptp = PtpClock::start(
        PtpConfig::multicast(args.aes67_ptp, args.aes67_ptp_domain, source),
        clock.clone(),
    )
    .map_err(|e| anyhow::anyhow!("AES67: cannot start PTP: {e}"))?;
    let mut config = aes67::Aes67Config::new(dest, args.aes67_channels, &args.aes67_name);
    config.source = Some(source);
    config.ttl = args.aes67_ttl;
    config.latency_ns = args.aes67_latency_ms as i64 * 1_000_000;
    let stream =
        aes67::Aes67Stream::new(config, clock, ptp).map_err(|e| anyhow::anyhow!("AES67: {e}"))?;
    aes67::describe(&stream);
    if aes67::install(stream.clone()).is_err() {
        anyhow::bail!("the AES67 stream is already running");
    }
    if !args.no_sap {
        tokio::spawn(stream.clone().announce_forever());
    }
    let mdns = start_ravenna(&stream, args).await.unwrap_or_else(|e| {
        tracing::warn!("RAVENNA equipment can't find the AES67 stream: {e}");
        None
    });
    Ok(Aes67Announced { stream, mdns })
}

/// Serve the stream's description over RTSP and, unless mDNS is off,
/// announce where.
async fn start_ravenna(
    stream: &Arc<aes67::Aes67Stream>,
    args: &Args,
) -> Result<Option<Announcement>> {
    let port = args.aes67_rtsp_port;
    if port == 0 {
        return Ok(None);
    }
    let source = stream.source();
    let listener = tokio::net::TcpListener::bind((source, port))
        .await
        .map_err(|e| {
            anyhow::anyhow!("can't listen on {source}:{port} ({e}); give another --aes67-rtsp-port")
        })?;
    tokio::spawn(stream.clone().serve_rtsp(listener));
    info!("AES67 description on rtsp://{source}:{port}");
    if args.no_mdns {
        return Ok(None);
    }
    let name = &stream.config().name;
    let announced = aes67::ravenna::announce(name, source, port)
        .map_err(|e| anyhow::anyhow!("can't announce it over mDNS: {e}"))?;
    Ok(Some(announced))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize tracing
    let level = if args.verbose { "debug" } else { "info" };
    tracing_subscriber::fmt()
        .with_env_filter(format!(
            "audio_ninja_daemon={},audio_ninja={}",
            level, level
        ))
        .init();

    info!("Audio Ninja Daemon starting...");
    // The "Audio Ninja" output of a daemon that was killed would swallow the
    // computer's sound.
    tokio::task::spawn_blocking(system_audio::clean_up);

    // Initialize engine state (spawns the audio engine thread)
    info!("Audio output: {:?}", args.output);
    let store = if args.no_config {
        None
    } else {
        args.config
            .clone()
            .or_else(ConfigStore::default_path)
            .map(ConfigStore::new)
    };
    let sendspin_key = store
        .as_ref()
        .map(|s| s.path().with_file_name("sendspin-key"));
    let token_file = store
        .as_ref()
        .map(|s| TokenFile::new(auth::token_path_for(s.path())));
    let (mut app_state, saved) = match store {
        Some(store) => {
            info!("Setup file: {}", store.path().display());
            (AppState::with_config(args.output, store), true)
        }
        None => {
            info!("Setup is not saved (--no-config, or no config directory)");
            let state = AppState::new(args.output);
            let audio = state.engine.read().await.audio();
            audio.set_processing(ProcessingConfig::for_new_setup());
            (state, false)
        }
    };
    if args.simulated_mic {
        tracing::warn!("Calibration uses a simulated microphone: its corrections are made up");
        let audio = app_state.engine.read().await.audio();
        let phones = app_state.phones.clone();
        app_state = app_state
            .with_recorder(phone_mic::rehearse(
                phones,
                simulated_mic::recorder(audio.clone()),
            ))
            .with_microphones(simulated_mic::microphone(audio, Default::default()));
    }
    if args.no_mdns {
        app_state.receivers = Arc::new(receivers::ReceiverHub::announced(false));
    }

    app_state.updates = Arc::new(updates::UpdateService::new(
        &args.updates_url,
        !args.no_update_check,
    ));

    // How the API is reached: flags, then `[api]` in the setup file, then
    // this computer only.
    let api_config = app_state
        .config_view()
        .map(|v| v.config.api)
        .unwrap_or_default();
    let bind = args
        .bind
        .clone()
        .or(api_config.bind)
        .unwrap_or_else(|| "127.0.0.1".into());
    let bind_ip: IpAddr = bind
        .parse()
        .map_err(|e| anyhow::anyhow!("bind address {bind:?}: {e}"))?;
    let port = args.port.or(api_config.port).unwrap_or(8080);
    let require_token_for_loopback =
        args.require_token_for_loopback || api_config.require_token_for_loopback;

    // Before restoring, so saved routes to Snapcast clients are valid.
    let _mdns = match args.snapcast_port {
        Some(port) => start_snapcast(&app_state, &args, port).await?,
        None => None,
    };
    let _speaker_mdns = match (args.speaker_port, args.timesync_port) {
        (Some(port), Some(ts)) => {
            let clock = app_state.engine.read().await.audio().clock();
            start_speakers(clock, &args, port, ts)?
        }
        _ => None,
    };
    let _sendspin_mdns = match args.sendspin_port {
        Some(port) => {
            let clock = app_state.engine.read().await.audio().clock();
            start_sendspin(clock, &args, port, sendspin_key).await?
        }
        None => None,
    };
    let aes67_announced = match args.aes67_dest {
        Some(dest) => {
            let clock = app_state.engine.read().await.audio().clock();
            Some(start_aes67(clock, &args, dest).await?)
        }
        None => None,
    };
    // Before restoring, so saved zones on HTTP streams are valid.
    let hub = streams::hub(&app_state).await;
    hub.set_port(port);
    for name in &args.http_streams {
        let stream = hub
            .add_stream(name, audio_ninja::sink::http_stream::DEFAULT_BUFFER_MS)
            .map_err(|e| anyhow::anyhow!("--http-stream: {e}"))?;
        info!(
            "HTTP audio stream {} at {}",
            stream.sink_id(),
            audio_ninja::sink::http_stream::stream_path(
                stream.sink_id(),
                audio_ninja::sink::http_stream::StreamFormat::Wav,
                stream.share_token()
            )
        );
    }
    // Before restoring, so saved zones on DLNA renderers are valid.
    let dlna_server = dlna::install(
        &app_state,
        audio_ninja::sink::dlna::ssdp::MULTICAST,
        !auth::is_loopback(bind_ip),
    )
    .await;
    if !args.no_dlna_search {
        dlna_server.start_discovery();
        info!("Looking for DLNA/UPnP renderers (SSDP)");
    }
    let cast_server = cast::install(&app_state, !auth::is_loopback(bind_ip)).await;
    if !args.no_cast_search {
        match cast_server.start_discovery() {
            Ok(()) => info!("Looking for Google Cast devices (mDNS)"),
            Err(e) => tracing::warn!("not looking for Google Cast devices: {e}"),
        }
    }
    if saved {
        app_state.restore().await;
    }
    updates::start(&app_state);

    if let Some(port) = args.timesync_port {
        // Speakers on other machines must reach time sync.
        let host = if args.speaker_port.is_some() {
            &args.speaker_bind
        } else {
            &bind
        };
        let addr: SocketAddr = format!("{}:{}", host, port).parse()?;
        let socket = tokio::net::UdpSocket::bind(addr).await?;
        let clock: Arc<dyn audio_ninja::clock::Clock> =
            app_state.engine.read().await.audio().clock();
        info!("Time sync on udp://{}", addr);
        tokio::spawn(async move {
            if let Err(e) = audio_ninja::timesync::serve(socket, clock).await {
                tracing::error!("time sync stopped: {e}");
            }
        });
    }

    let allowed_origins = AllowedOrigins::new(&args.allow_origins)?;

    // Other devices always need the token; this computer only when asked.
    let remote = !auth::is_loopback(bind_ip);
    let (api_auth, token_source) = ApiAuth::setup(
        token_file,
        remote || require_token_for_loopback,
        !require_token_for_loopback,
    )
    .map_err(|e| anyhow::anyhow!("API token: {e}"))?;
    match &token_source {
        TokenSource::Created(path) => info!(
            "Made an API token in {}; show it with `audio-ninja token show`",
            path.display()
        ),
        TokenSource::Loaded(path) => info!("API token: {}", path.display()),
        TokenSource::Unsaved(token) => tracing::warn!(
            "API token (not saved, --no-config; a new one is made each start): {token}"
        ),
        TokenSource::None => {}
    }
    if remote {
        tracing::warn!(
            "Remote access is on: other devices can reach the API with the token. \
             It travels as plain HTTP, so use this only on a network you trust."
        );
    } else {
        info!("The API is reachable from this computer only (use --bind 0.0.0.0 to allow other devices)");
    }
    if require_token_for_loopback {
        info!("Requests from this computer need the API token too");
    }
    let api_auth = Arc::new(api_auth);

    let addr = SocketAddr::new(bind_ip, port);

    // Build REST API routes
    let app = Router::new()
        // Status and info
        .route("/api/v1/status", get(api::status))
        .route("/api/v1/info", get(api::info))
        .route("/api/v1/config", get(api::get_config))
        // Speaker management
        .route("/api/v1/speakers", get(speakers::list))
        .route("/api/v1/speakers/discover", post(speakers::discover))
        .route("/api/v1/speakers/{id}", get(speakers::get_one))
        .route("/api/v1/speakers/{id}", delete(speakers::remove))
        // Layout configuration
        .route("/api/v1/layout", get(api::get_layout))
        .route("/api/v1/layout", post(api::set_layout))
        .route(
            "/api/v1/layouts",
            get(layouts::list_layouts).post(layouts::create),
        )
        .route("/api/v1/layouts/presets", get(layouts::list_presets))
        .route("/api/v1/layouts/import", post(layouts::import))
        .route(
            "/api/v1/layouts/{id}",
            get(layouts::get_saved)
                .put(layouts::update)
                .delete(layouts::remove),
        )
        .route("/api/v1/layouts/{id}/activate", post(layouts::activate))
        .route("/api/v1/layouts/{id}/export", get(layouts::export))
        // Where the listener sits (seats.rs)
        .route("/api/v1/seats", get(seats::get_seats).post(seats::create))
        .route("/api/v1/seats/current", post(seats::sit))
        .route(
            "/api/v1/seats/{id}",
            put(seats::update).delete(seats::remove),
        )
        // Transport control
        .route("/api/v1/bass", get(bass::get_bass).post(bass::set_bass))
        .route(
            "/api/v1/room-noise",
            get(room_noise::get_room_noise).post(room_noise::set_room_noise),
        )
        .route(
            "/api/v1/anti-noise",
            get(anti_noise::get_anti_noise).post(anti_noise::set_anti_noise),
        )
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route("/api/v1/transport/status", get(api::transport_status))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/load-input", post(api::load_live_input))
        .route(
            "/api/v1/transport/load-url",
            post(netstream::load_url_route),
        )
        .route("/api/v1/transport/mode", post(api::set_transport_mode))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .route("/api/v1/transport/seek", post(api::transport_seek))
        // What is playing, and its cover (now_playing.rs)
        .route("/api/v1/now-playing", get(now_playing::get_now_playing))
        .route("/api/v1/now-playing/artwork", get(now_playing::get_artwork))
        // Processing chain (loudness, DRC, headroom, binaural)
        .route(
            "/api/v1/processing",
            get(api::get_processing).post(api::set_processing),
        )
        .route("/api/v1/processing/ears", ears::route())
        // Input/Output management
        .route("/api/v1/input/devices", get(api::list_input_devices))
        .route("/api/v1/input/select", post(api::select_input_source))
        .route("/api/v1/input/status", get(api::input_status))
        .route("/api/v1/input/system", get(api::system_audio_status))
        .route(
            "/api/v1/input/noise-reduction",
            post(inputs::set_noise_reduction),
        )
        .route("/api/v1/output/devices", get(api::list_output_devices))
        .route("/api/v1/output/select", post(api::select_output_device))
        .route("/api/v1/output/status", get(api::output_status))
        // Sinks & routing
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/sinks/active", get(api::active_sinks))
        .route("/api/v1/aes67", get(api::aes67_status))
        .route("/api/v1/sinks/default", post(api::set_default_sink))
        .route("/api/v1/sinks/codec", post(api::set_sink_codec))
        .route("/api/v1/sinks/use", post(outputs::set_use))
        .route(
            "/api/v1/routing",
            get(api::get_routing).post(api::set_routing),
        )
        .route("/api/v1/routing/test-tone", post(api::test_tone))
        // Calibration
        .route("/api/v1/calibration/start", post(api::calibration_start))
        .route("/api/v1/calibration/status", get(api::calibration_status))
        .route("/api/v1/calibration/apply", post(api::calibration_apply))
        .route("/api/v1/calibration/cancel", post(api::calibration_cancel))
        .route("/api/v1/calibration/export", get(api::calibration_export))
        .route("/api/v1/calibration/microphone", get(phone_mic::connect))
        .route("/api/v1/placement", get(placement::view))
        .route("/api/v1/placement/measure", post(placement::measure))
        .route("/api/v1/placement/cancel", post(placement::cancel))
        .route("/api/v1/placement/known", post(placement::set_known))
        .route("/api/v1/placement/apply", post(placement::apply))
        .route("/api/v1/placement/undo", post(placement::undo))
        // Statistics and monitoring
        .route("/api/v1/stats", get(api::stats))
        .route("/api/v1/stats/latency", get(api::stats_latency))
        .route("/api/v1/stats/daemon", get(api::stats_daemon))
        .route("/api/v1/stats/sync", get(speakers::sync))
        .route("/api/v1/stats/audio-levels", get(api::stats_audio_levels))
        .route("/api/v1/speakers/{id}/stats", get(speakers::stats))
        // HTTP audio streams and stereo zones (streams.rs). /api/v1/streams
        // and /api/v1/zones need the API token like the rest; /stream/ is
        // left alone by the token check (auth.rs) and checks its own stream
        // token.
        .route(
            "/api/v1/streams",
            get(streams::list_streams).post(streams::create_stream),
        )
        .route("/api/v1/streams/{name}", delete(streams::delete_stream))
        .route(
            "/api/v1/zones",
            get(streams::get_zones).post(streams::set_zones),
        )
        .route("/stream/{file}", get(streams::serve_stream))
        // Play queue (queue.rs)
        .route(
            "/api/v1/queue",
            get(queue::get_queue).post(queue::add).delete(queue::clear),
        )
        .route("/api/v1/queue/mode", post(queue::mode))
        .route("/api/v1/queue/move", post(queue::move_item))
        .route("/api/v1/queue/play", post(queue::play))
        .route("/api/v1/queue/next", post(queue::next))
        .route("/api/v1/queue/previous", post(queue::previous))
        .route("/api/v1/queue/{id}", delete(queue::remove))
        // Saved playlists (saved_playlists.rs)
        .merge(saved_playlists::routes())
        // Music library and uploads (library/)
        .route("/api/v1/library", get(library::list))
        .route("/api/v1/library/search", get(library::search))
        .route("/api/v1/library/artists", get(library::artists))
        .route("/api/v1/library/albums", get(library::albums))
        .route("/api/v1/library/queue", post(library::queue_path))
        .route("/api/v1/library/upload", post(library::upload))
        .route("/api/v1/library/uploads", post(library::set_uploads))
        .route(
            "/api/v1/library/uploads/{name}",
            delete(library::delete_upload),
        )
        .route(
            "/api/v1/library/folders",
            get(library::get_settings).post(library::add_folder),
        )
        .route(
            "/api/v1/library/folders/{id}",
            delete(library::remove_folder),
        )
        .route("/api/v1/library/rescan", post(library::rescan))
        .route("/api/v1/dlna", get(dlna::list_renderers))
        .route("/api/v1/dlna/search", post(dlna::search))
        .route(
            "/api/v1/dlna/{udn}",
            get(dlna::get_renderer).post(dlna::update_renderer),
        )
        .route(
            "/api/v1/dlna/{udn}/volume",
            get(dlna::get_volume).post(dlna::set_volume),
        )
        .route("/api/v1/cast", get(cast::list_devices))
        .route("/api/v1/cast/search", post(cast::search))
        .route(
            "/api/v1/cast/{id}",
            get(cast::get_device).post(cast::update_device),
        )
        .route("/api/v1/cast/{id}/start", post(cast::start_device))
        .route(
            "/api/v1/cast/{id}/volume",
            get(cast::get_volume).post(cast::set_volume),
        )
        // Receivers: what phones and apps send audio to (receivers/). Each
        // listens on a port of its own; these routes only manage them.
        .route(
            "/api/v1/receivers",
            get(receivers::list).post(receivers::set_policy),
        )
        .route(
            "/api/v1/receivers/{id}",
            get(receivers::get_one).post(receivers::update),
        )
        .route(
            "/api/v1/receivers/{id}/pairing",
            post(receivers::pairing::update),
        )
        .route(
            "/api/v1/receivers/{id}/pairing/token",
            get(receivers::pairing::token),
        )
        .route(
            "/api/v1/receivers/{id}/pairing/{server}",
            delete(receivers::pairing::forget),
        )
        // Players of the Sendspin server, to pair them
        .route("/api/v1/sendspin/players", get(sendspin_players::list))
        .route(
            "/api/v1/sendspin/players/{id}",
            delete(sendspin_players::unpair),
        )
        .route(
            "/api/v1/sendspin/players/{id}/pairing",
            post(sendspin_players::pair).delete(sendspin_players::cancel),
        )
        // Broadcasting to many Auracast devices (auracast.rs)
        .route(
            "/api/v1/auracast",
            get(auracast::get_auracast).post(auracast::set_auracast),
        )
        // Home Assistant through an MQTT broker (mqtt/)
        .route("/api/v1/mqtt", get(mqtt::get_mqtt).post(mqtt::set_mqtt))
        // Whether a newer version is out (updates.rs)
        .route(
            "/api/v1/updates",
            get(updates::get_updates).post(updates::set_updates),
        )
        .route("/api/v1/updates/check", post(updates::check_updates))
        // Live events (WebSocket)
        .route("/api/v1/events", get(events::events_ws))
        // API token, and what another device needs to connect (pairing.rs)
        .merge(auth::routes(api_auth.clone()))
        .merge(pairing::routes(api_auth.clone(), addr));
    // Only the app, on the desktop or served here (and origins passed with
    // --allow-origin), may call the API from a browser (origin_guard.rs), and
    // requests from other devices need the token (auth.rs). The app's own files
    // come after those checks: a browser loads them before it has the token.
    let batteries = batteries::watch(app_state.clone());
    let broadcast = app_state.auracast.clone();
    let app = ui::serve(auth::secure(app, api_auth, &allowed_origins)).with_state(app_state);
    if !ui::is_built() {
        tracing::warn!("This daemon was built without the app: run `make ui`, then build it again");
    }

    // Start server
    let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| {
        anyhow::anyhow!(
            "can't listen on http://{addr}: {e}. If another program or another daemon \
             has this port, stop it, or choose a port with --port"
        )
    })?;
    info!("Listening on http://{addr}");
    tokio::spawn(batteries);
    if ui::is_built() {
        info!("Open the app in a browser: {}", ui::address(addr));
    }
    let announcement = (remote && !args.no_mdns).then(|| {
        pairing::Announcement::start(addr, &host_name())
            .map_err(|e| tracing::warn!("could not announce this daemon over mDNS: {e}"))
    });

    // The peer address tells the token check who is on this computer,
    // and binds stream tokens to the renderer they were issued for.
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    );
    tokio::select! {
        ended = server => ended?,
        () = told_to_stop() => info!("Stopping"),
    }
    let _ = tokio::task::spawn_blocking(move || {
        if let Some(a) = aes67_announced {
            a.withdraw();
        }
        drop(announcement);
        broadcast.shut_down();
    })
    .await;
    let _ = tokio::task::spawn_blocking(system_audio::shut_down).await;
    // Without waiting for connections, or for threads that never end.
    std::process::exit(0)
}

/// Ctrl+C, or on Unix a request to end from the system.
async fn told_to_stop() {
    let interrupted = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminated) = signal(SignalKind::terminate()) {
            tokio::select! {
                () = interrupted => {}
                _ = terminated.recv() => {}
            }
            return;
        }
    }
    interrupted.await;
}
