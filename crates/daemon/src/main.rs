// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja Daemon - Background service for audio engine
//!
//! This daemon runs the core audio engine as a system service and exposes
//! a REST API for control and monitoring by GUI clients or CLI tools.

use anyhow::Result;
use axum::{
    middleware,
    routing::{delete, get, post},
    Router,
};
use clap::Parser;
use std::{net::SocketAddr, sync::Arc, time::Instant};
use tokio::sync::RwLock;
use tracing::info;

use audio_ninja_daemon::{
    api,
    engine::EngineState,
    origin_guard::{reject_unknown_origins, AllowedOrigins},
    AppState,
};

#[derive(Parser, Debug)]
#[command(name = "audio-ninja-daemon")]
#[command(about = "Audio Ninja background engine daemon", long_about = None)]
struct Args {
    /// HTTP API port
    #[arg(short, long, default_value = "8080")]
    port: u16,

    /// Bind address
    #[arg(short, long, default_value = "127.0.0.1")]
    bind: String,

    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Another browser origin allowed to call the API, besides the bundled
    /// GUI (repeatable), e.g. `--allow-origin http://localhost:5173`
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    allow_origins: Vec<String>,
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

    // Initialize engine state
    let engine_state = EngineState::new();
    let app_state = AppState {
        engine: Arc::new(RwLock::new(engine_state)),
        started_at: Instant::now(),
    };

    let allowed_origins = AllowedOrigins::new(&args.allow_origins)?;

    // Build REST API routes
    let app = Router::new()
        // Status and info
        .route("/api/v1/status", get(api::status))
        .route("/api/v1/info", get(api::info))
        // Speaker management
        .route("/api/v1/speakers", get(api::list_speakers))
        .route("/api/v1/speakers/discover", post(api::discover_speakers))
        .route("/api/v1/speakers/{id}", get(api::get_speaker))
        .route("/api/v1/speakers/{id}", delete(api::remove_speaker))
        // Layout configuration
        .route("/api/v1/layout", get(api::get_layout))
        .route("/api/v1/layout", post(api::set_layout))
        // Transport control
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route("/api/v1/transport/status", get(api::transport_status))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/mode", post(api::set_transport_mode))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .route("/api/v1/transport/seek", post(api::transport_seek))
        // Input/Output management
        .route("/api/v1/input/devices", get(api::list_input_devices))
        .route("/api/v1/input/select", post(api::select_input_source))
        .route("/api/v1/input/status", get(api::input_status))
        .route("/api/v1/output/devices", get(api::list_output_devices))
        .route("/api/v1/output/select", post(api::select_output_device))
        .route("/api/v1/output/status", get(api::output_status))
        // Calibration
        .route("/api/v1/calibration/start", post(api::calibration_start))
        .route("/api/v1/calibration/status", get(api::calibration_status))
        .route("/api/v1/calibration/apply", post(api::calibration_apply))
        // Statistics and monitoring
        .route("/api/v1/stats", get(api::stats))
        .route("/api/v1/stats/network", get(api::stats_network))
        .route("/api/v1/stats/latency", get(api::stats_latency))
        .route("/api/v1/stats/daemon", get(api::stats_daemon))
        .route("/api/v1/stats/sync", get(api::stats_sync))
        .route(
            "/api/v1/stats/audio-levels",
            get(api::stats_audio_levels),
        )
        .route("/api/v1/speakers/{id}/stats", get(api::speaker_stats))
        // Only the GUI (and origins passed with --allow-origin) may call the
        // API from a browser; see origin_guard.rs.
        .layer(middleware::from_fn_with_state(
            allowed_origins.clone(),
            reject_unknown_origins,
        ))
        .layer(allowed_origins.cors_layer())
        .with_state(app_state);

    // Start server
    let addr: SocketAddr = format!("{}:{}", args.bind, args.port).parse()?;
    info!("Listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
