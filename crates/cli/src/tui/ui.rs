// SPDX-License-Identifier: Apache-2.0

//! UI rendering logic

use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Tabs, Wrap},
    Frame,
};

use super::app::{App, Screen};

pub fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(3),
                Constraint::Min(3),
                Constraint::Length(2),
            ]
            .as_ref(),
        )
        .split(f.area());

    draw_header(f, chunks[0], app);
    draw_content(f, chunks[1], app);
    draw_footer(f, chunks[2], app);
}

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let screens = vec![
        "Dashboard",
        "Speakers",
        "Layout",
        "Transport",
        "Input",
        "Output",
        "Calibration",
    ];
    let current = match app.current_screen {
        Screen::Dashboard => 0,
        Screen::Speakers => 1,
        Screen::Layout => 2,
        Screen::Transport => 3,
        Screen::Input => 4,
        Screen::Output => 5,
        Screen::Calibration => 6,
    };

    let tabs = Tabs::new(screens)
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .title("Audio Ninja"),
        )
        .select(current)
        .style(Style::default().fg(Color::White))
        .highlight_style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        );

    f.render_widget(tabs, area);
}

fn draw_content(f: &mut Frame, area: Rect, app: &App) {
    match app.current_screen {
        Screen::Dashboard => draw_dashboard(f, area, app),
        Screen::Speakers => draw_speakers(f, area, app),
        Screen::Layout => draw_layout(f, area, app),
        Screen::Transport => draw_transport(f, area, app),
        Screen::Input => draw_input(f, area, app),
        Screen::Output => draw_output(f, area, app),
        Screen::Calibration => draw_calibration(f, area, app),
    }
}

fn draw_dashboard(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Dashboard")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)].as_ref())
        .split(inner);

    let mut status_text = vec![Line::from(Span::styled(
        "Daemon Status",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(status) = &app.status {
        status_text.push(Line::from(format!("{}", status)));
    } else {
        status_text.push(Line::from(Span::styled(
            "Loading...",
            Style::default().fg(Color::Yellow),
        )));
    }

    let status_para = Paragraph::new(status_text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(status_para, chunks[0]);

    let mut stats_text = vec![Line::from(Span::styled(
        "Statistics",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(stats) = &app.stats {
        stats_text.push(Line::from(format!("{}", stats)));
    } else {
        stats_text.push(Line::from(Span::styled(
            "Loading...",
            Style::default().fg(Color::Yellow),
        )));
    }

    let stats_para = Paragraph::new(stats_text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(stats_para, chunks[1]);
}

fn draw_speakers(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Speakers")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut text = vec![Line::from(Span::styled(
        "Speakers on the network",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];
    text.extend(match app.speakers.as_ref().map(|s| s.as_array()) {
        Some(Some(speakers)) if speakers.is_empty() => {
            vec![Line::from(
                "None here. They join by themselves once they run",
            )]
        }
        Some(Some(speakers)) => speakers.iter().map(speaker_line).collect(),
        _ => vec![Line::from(LOADING)],
    });

    let para = Paragraph::new(text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(para, inner);
}

/// A speaker from `GET /speakers`.
fn speaker_line(speaker: &serde_json::Value) -> Line<'static> {
    let name = speaker["name"].as_str().unwrap_or("?");
    let (state, color) = match (&speaker["online"], &speaker["playing"]) {
        (_, serde_json::Value::Bool(true)) => ("playing", Color::Green),
        (serde_json::Value::Bool(true), _) => ("ready", Color::Cyan),
        _ => ("not there", Color::Yellow),
    };
    Line::from(vec![
        Span::raw(format!("  {name}: ")),
        Span::styled(state, Style::default().fg(color)),
    ])
}

fn draw_layout(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Layout")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut text = vec![Line::from(Span::styled(
        "Current Layout",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(layout) = &app.layout {
        text.push(Line::from(format!("{}", layout)));
    } else {
        text.push(Line::from(Span::styled(
            "Loading...",
            Style::default().fg(Color::Yellow),
        )));
    }

    text.push(Line::from(""));
    text.push(Line::from("Available presets: stereo, 5.1, 7.1"));

    let para = Paragraph::new(text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(para, inner);
}

fn draw_transport(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Transport")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut text = vec![Line::from(Span::styled(
        "Playback Control",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(status) = &app.transport_status {
        text.extend(track_lines(app.now_playing.as_ref()));
        text.extend(transport_lines(status));
    } else {
        text.push(Line::from(Span::styled(
            "Loading...",
            Style::default().fg(Color::Yellow),
        )));
    }

    text.push(Line::from(""));
    text.push(Line::from("Keys: [p] play or pause  [s] stop"));

    let para = Paragraph::new(text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(para, inner);
}

/// Title, artist and album from a `now_playing` event or `GET /now-playing`:
/// a line for each that is known.
fn track_lines(now: Option<&serde_json::Value>) -> Vec<Line<'static>> {
    [("Title", "title"), ("Artist", "artist"), ("Album", "album")]
        .into_iter()
        .filter_map(|(name, field)| {
            let value = now?[field].as_str()?;
            Some(Line::from(format!("{:<10}{value}", format!("{name}:"))))
        })
        .collect()
}

/// State, source and position from a `transport` event or
/// `GET /transport/playback-status`.
fn transport_lines(status: &serde_json::Value) -> Vec<Line<'static>> {
    let state = status["transport_state"].as_str().unwrap_or("Stopped");
    let source = status["file"]
        .as_str()
        .map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string())
        .or_else(|| {
            status["live"]["device"]
                .as_str()
                .map(|d| format!("Live: {d}"))
        })
        .or_else(|| {
            let stream = &status["stream"];
            let name = stream["station"].as_str().or(stream["url"].as_str())?;
            Some(format!("Stream: {name}"))
        })
        .unwrap_or_else(|| "nothing loaded".into());
    let rate = status["sample_rate"].as_u64().unwrap_or(48_000).max(1);
    let clock = |frames: u64| {
        let s = frames / rate;
        format!("{}:{:02}", s / 60, s % 60)
    };
    let position = clock(status["position"].as_u64().unwrap_or(0));
    let total = status["total_samples"].as_u64().unwrap_or(0);
    let mut lines = vec![
        Line::from(format!("State:    {state}")),
        Line::from(format!("Source:   {source}")),
        Line::from(if total > 0 {
            format!("Position: {position} / {}", clock(total))
        } else {
            format!("Position: {position}")
        }),
    ];
    if let Some(e) = status["last_error"].as_str() {
        lines.push(Line::from(Span::styled(
            format!("Last error: {e}"),
            Style::default().fg(Color::Red),
        )));
    }
    lines
}

fn draw_calibration(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Calibration")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut text = vec![Line::from(Span::styled(
        "Calibration Status",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(status) = &app.calibration_status {
        text.push(Line::from(format!("{}", status)));
    } else {
        text.push(Line::from(Span::styled(
            "No active calibration",
            Style::default().fg(Color::Yellow),
        )));
    }

    text.push(Line::from(""));
    text.push(Line::from(if app.is_calibrating() {
        "Keys: [c] cancel"
    } else {
        "Keys: [c] calibrate  [a] apply the corrections"
    }));

    let para = Paragraph::new(text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(para, inner);
}

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    let help_text = if let Some(error) = &app.error_message {
        Line::from(Span::styled(
            format!("Error: {}", error),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ))
    } else if let Some(notice) = &app.notice {
        Line::from(Span::styled(
            notice.clone(),
            Style::default().fg(Color::Green),
        ))
    } else {
        let mut keys = vec![("[←/→]", "Screens")];
        if matches!(app.current_screen, Screen::Input | Screen::Output) {
            keys.extend([("[↑/↓]", "Mark"), ("[Enter]", "Use")]);
        }
        keys.extend([("[p]", "Play/pause"), ("[s]", "Stop")]);
        keys.extend([("[r]", "Refresh"), ("[q]", "Quit")]);
        let mut spans = Vec::new();
        for (key, does) in keys {
            spans.push(Span::styled(key, Style::default().fg(Color::Yellow)));
            spans.push(Span::raw(format!(" {does} • ")));
        }
        spans.push(if app.events_live {
            Span::styled("live", Style::default().fg(Color::Green))
        } else {
            Span::styled("polling", Style::default().fg(Color::Yellow))
        });
        Line::from(spans)
    };

    let footer = Paragraph::new(help_text)
        .block(Block::default().borders(Borders::TOP))
        .alignment(Alignment::Left);

    f.render_widget(footer, area);
}

fn draw_input(f: &mut Frame, area: Rect, app: &App) {
    let chosen = match &app.input_status {
        Some(status) => match status["device"].as_str() {
            Some(device) => format!("Chosen: {device}"),
            None => "None chosen, so the system's default input is used".into(),
        },
        None => LOADING.into(),
    };
    draw_devices(
        f,
        area,
        app,
        "Input",
        "Inputs of the daemon's computer",
        vec![chosen],
    );
}

fn draw_output(f: &mut Frame, area: Rect, app: &App) {
    let playing = app.transport_status.as_ref().map(|s| &s["output"]);
    let chosen = app.output_status.as_ref().map(|s| &s["device"]);
    let mut lines = Vec::new();
    if let Some(device) = chosen.and_then(|d| d.as_str()) {
        lines.push(format!("Chosen:  {device}"));
    }
    lines.push(match playing {
        Some(output) => format!("Playing: {}", output.as_str().unwrap_or("nothing now")),
        None => LOADING.into(),
    });
    lines.push("All outputs, network speakers included: audio-ninja sinks list".into());
    draw_devices(
        f,
        area,
        app,
        "Output",
        "Sound cards of the daemon's computer",
        lines,
    );
}

const LOADING: &str = "Loading...";

/// A list of devices, the marked one shown as such, and what is in use.
fn draw_devices(
    f: &mut Frame,
    area: Rect,
    app: &App,
    title: &str,
    heading: &str,
    in_use: Vec<String>,
) {
    let block = Block::default()
        .title(title.to_string())
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut text: Vec<Line> = in_use.into_iter().map(Line::from).collect();
    text.push(Line::from(""));
    text.push(Line::from(Span::styled(
        heading.to_string(),
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    )));
    match app.devices() {
        None => text.push(Line::from(LOADING)),
        Some(devices) if devices.is_empty() => text.push(Line::from("None found")),
        Some(devices) => {
            let marked = app.selected_index.min(devices.len() - 1);
            let first = text.len();
            text.extend(devices.iter().enumerate().map(|(i, d)| {
                if i == marked {
                    let style = Style::default().fg(Color::Yellow);
                    Line::from(Span::styled(format!("> {}", device_text(d)), style))
                } else {
                    Line::from(format!("  {}", device_text(d)))
                }
            }));
            // Keep the marked one in view when the list is longer than the screen.
            let below = (first + marked + 1).saturating_sub(inner.height as usize);
            text.drain(first..first + below.min(marked));
        }
    }

    let para = Paragraph::new(text).block(Block::default().borders(Borders::LEFT));
    f.render_widget(para, inner);
}

fn device_text(device: &serde_json::Value) -> String {
    let mut text = device["name"].as_str().unwrap_or("?").to_string();
    if let Some(kind) = device["device_type"].as_str().filter(|k| !k.is_empty()) {
        text.push_str(&format!(" ({kind})"));
    }
    if device["is_default"] == true {
        text.push_str(", the system's default");
    }
    if device["available"] == false {
        text.push_str(", can't be used now");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(lines: Vec<Line<'_>>) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn what_plays_is_named() {
        let now = json!({ "title": "Song", "artist": "The Band", "album": null });
        assert_eq!(
            text(track_lines(Some(&now))),
            ["Title:    Song", "Artist:   The Band"]
        );
        assert!(track_lines(Some(&json!({ "title": null }))).is_empty());
        assert!(track_lines(None).is_empty());
        let station = json!({ "stream": { "station": "Radio One", "url": "http://x/" } });
        assert_eq!(
            text(transport_lines(&station))[1],
            "Source:   Stream: Radio One"
        );
    }

    /// A whole screen as text, on a terminal of 100 by `height`.
    fn screen(app: &App, height: u16) -> String {
        let backend = ratatui::backend::TestBackend::new(100, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        let buffer = terminal.backend().buffer();
        let cells = buffer.content.chunks(buffer.area.width as usize);
        cells
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect()
    }

    #[test]
    fn devices_are_the_daemons_and_never_made_up() {
        let mut app = App::new();
        for (tab, mine) in [(Screen::Input, "USB Audio"), (Screen::Output, "HDA Intel")] {
            app.current_screen = tab;
            let before = screen(&app, 24);
            assert!(before.contains("Loading..."), "{before}");
            for made_up in ["Microphone", "Loopback", "Built-in", "HDMI", "Headphones"] {
                assert!(!before.contains(made_up), "{before}");
            }
            let list = json!([
                { "id": "a", "name": "First", "device_type": "line-in", "available": false },
                { "id": "b", "name": mine, "device_type": "", "is_default": true },
            ]);
            app.input_devices = Some(list.clone());
            app.output_devices = Some(list);
            app.selected_index = 1;
            let after = screen(&app, 24);
            assert!(
                after.contains("  First (line-in), can't be used now"),
                "{after}"
            );
            let marked = format!("> {mine}, the system's default");
            assert!(after.contains(&marked), "{after}");
            app = App::new();
        }
    }

    #[test]
    fn network_speakers_are_listed_with_how_they_do() {
        let mut app = App::new();
        app.current_screen = Screen::Speakers;
        app.speakers = Some(json!([]));
        assert!(screen(&app, 24).contains("None here"));
        app.speakers = Some(json!([
            { "name": "Den (network speaker)", "online": true, "playing": true },
            { "name": "Hall (Snapcast)", "online": true, "playing": false },
            { "name": "TV", "online": false, "playing": false },
        ]));
        let shown = screen(&app, 24);
        for line in [
            "Den (network speaker): playing",
            "Hall (Snapcast): ready",
            "TV: not there",
        ] {
            assert!(shown.contains(line), "{shown}");
        }
    }

    #[test]
    fn no_devices_is_said() {
        let mut app = App::new();
        app.current_screen = Screen::Output;
        app.output_devices = Some(json!([]));
        app.transport_status = Some(json!({ "output": null }));
        let shown = screen(&app, 24);
        assert!(shown.contains("None found"), "{shown}");
        assert!(shown.contains("Playing: nothing now"), "{shown}");
    }

    #[test]
    fn the_marked_device_stays_in_view() {
        let mut app = App::new();
        app.current_screen = Screen::Input;
        let many: Vec<_> = (0..40)
            .map(|i| json!({ "name": format!("Mic {i}") }))
            .collect();
        app.input_devices = Some(json!(many));
        for marked in [0, 20, 39] {
            app.selected_index = marked;
            let shown = screen(&app, 16);
            assert!(shown.contains(&format!("> Mic {marked}")), "{shown}");
        }
    }

    #[test]
    fn the_result_of_a_key_is_shown() {
        let mut app = App::new();
        app.notice = Some("Paused".into());
        assert!(screen(&app, 24).contains("Paused"));
        app.set_error("nothing is loaded".into());
        assert!(screen(&app, 24).contains("Error: nothing is loaded"));
    }
}
