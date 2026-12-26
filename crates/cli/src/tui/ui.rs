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
        "Connected Speakers",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(speakers) = &app.speakers {
        text.push(Line::from(format!("{}", speakers)));
    } else {
        text.push(Line::from(Span::styled(
            "None here. Network speakers join as outputs: audio-ninja sinks list",
            Style::default().fg(Color::Yellow),
        )));
    }

    let para = Paragraph::new(text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(para, inner);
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
    text.push(Line::from("Controls: [P]lay  [S]top  [R]esume"));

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
    text.push(Line::from("Controls: [C]alibrate  [A]pply"));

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
    } else {
        Line::from(vec![
            Span::raw("Navigation: "),
            Span::styled("[←/→]", Style::default().fg(Color::Yellow)),
            Span::raw(" Tabs • "),
            Span::styled("[↑/↓]", Style::default().fg(Color::Yellow)),
            Span::raw(" Select • "),
            Span::styled("[q]", Style::default().fg(Color::Yellow)),
            Span::raw(" Quit • "),
            Span::styled("[r]", Style::default().fg(Color::Yellow)),
            Span::raw(" Refresh • "),
            if app.events_live {
                Span::styled("live", Style::default().fg(Color::Green))
            } else {
                Span::styled("polling", Style::default().fg(Color::Yellow))
            },
        ])
    };

    let footer = Paragraph::new(help_text)
        .block(Block::default().borders(Borders::TOP))
        .alignment(Alignment::Left);

    f.render_widget(footer, area);
}
fn draw_input(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Input Devices & Sources")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)].as_ref())
        .split(inner);

    // Input devices list
    let mut devices_text = vec![Line::from(Span::styled(
        "Available Input Devices",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(devices) = &app.input_devices {
        devices_text.push(Line::from(format!("{}", devices)));
    } else {
        devices_text.push(Line::from(Span::styled(
            "System Audio Loopback (default)",
            Style::default().fg(Color::Yellow),
        )));
        devices_text.push(Line::from(Span::styled(
            "External Microphone",
            Style::default().fg(Color::White),
        )));
    }

    let devices_para = Paragraph::new(devices_text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(devices_para, chunks[0]);

    // Current input status
    let mut status_text = vec![Line::from(Span::styled(
        "Current Input Source",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(status) = &app.input_status {
        status_text.push(Line::from(format!("{}", status)));
    } else {
        status_text.push(Line::from(Span::styled(
            "No input source active",
            Style::default().fg(Color::Yellow),
        )));
    }

    let status_para = Paragraph::new(status_text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(status_para, chunks[1]);
}

fn draw_output(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title("Output Devices")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    f.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)].as_ref())
        .split(inner);

    // Output devices list
    let mut devices_text = vec![Line::from(Span::styled(
        "Available Output Devices",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(devices) = &app.output_devices {
        devices_text.push(Line::from(format!("{}", devices)));
    } else {
        devices_text.push(Line::from(Span::styled(
            "Built-in Speaker",
            Style::default().fg(Color::Yellow),
        )));
        devices_text.push(Line::from(Span::styled(
            "Headphones (3.5mm jack)",
            Style::default().fg(Color::White),
        )));
        devices_text.push(Line::from(Span::styled(
            "HDMI Audio",
            Style::default().fg(Color::White),
        )));
    }

    let devices_para = Paragraph::new(devices_text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(devices_para, chunks[0]);

    // Current output status
    let mut status_text = vec![Line::from(Span::styled(
        "Current Output Device",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))];

    if let Some(status) = &app.output_status {
        status_text.push(Line::from(format!("{}", status)));
    } else {
        status_text.push(Line::from(Span::styled(
            "Built-in Speaker",
            Style::default().fg(Color::Yellow),
        )));
    }

    let status_para = Paragraph::new(status_text)
        .block(Block::default().borders(Borders::LEFT))
        .wrap(Wrap { trim: true });
    f.render_widget(status_para, chunks[1]);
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
}
