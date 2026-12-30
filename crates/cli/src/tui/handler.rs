// SPDX-License-Identifier: Apache-2.0

//! What the keys do

use super::app::{App, Screen};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde_json::{json, Value};
use std::time::Duration;

/// What the loop has to do after a key.
#[derive(Debug, PartialEq)]
pub enum Action {
    /// Nothing more.
    None,
    /// Ask the daemon for everything again.
    Refresh,
    /// Send a request, and show `done` when the daemon took it.
    Post {
        path: &'static str,
        body: Option<Value>,
        done: &'static str,
    },
}

impl Action {
    fn post(path: &'static str, done: &'static str) -> Self {
        Self::Post {
            path,
            body: None,
            done,
        }
    }
}

/// Wait a moment for a key, and act on it.
pub fn handle_input(app: &mut App) -> Action {
    if crossterm::event::poll(Duration::from_millis(100)).unwrap_or(false) {
        if let Ok(Event::Key(key)) = crossterm::event::read() {
            return on_key(app, key);
        }
    }
    Action::None
}

pub fn on_key(app: &mut App, key: KeyEvent) -> Action {
    // Windows also reports keys that are let go.
    if key.kind == KeyEventKind::Release {
        return Action::None;
    }
    app.clear_message();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        if key.code == KeyCode::Char('c') {
            app.quit();
        }
        return Action::None;
    }
    let calibration = app.current_screen == Screen::Calibration;
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => app.quit(),
        KeyCode::Right | KeyCode::Char('n') => app.next_screen(),
        KeyCode::Left => app.previous_screen(),
        KeyCode::Down | KeyCode::Char('j') => app.next_item(),
        KeyCode::Up | KeyCode::Char('k') => app.previous_item(),
        KeyCode::Char('r') => return Action::Refresh,
        KeyCode::Char('p') if app.is_playing() => {
            return Action::post("/transport/pause", "Paused");
        }
        KeyCode::Char('p') => return Action::post("/transport/play", "Playing"),
        KeyCode::Char('s') => return Action::post("/transport/stop", "Stopped"),
        KeyCode::Char('c') if calibration && app.is_calibrating() => {
            return Action::post("/calibration/cancel", "Calibration cancelled");
        }
        KeyCode::Char('c') if calibration => {
            return Action::post(
                "/calibration/start",
                "Measuring with the microphone at the listening position. Keep the room quiet",
            );
        }
        KeyCode::Char('a') if calibration => {
            return Action::post("/calibration/apply", "The corrections are in use");
        }
        KeyCode::Enter => return choose(app),
        _ => {}
    }
    Action::None
}

/// Use the marked input or output.
fn choose(app: &mut App) -> Action {
    if app
        .selected_device()
        .is_some_and(|d| d["available"] == false)
    {
        app.set_error("this device can't be used now".into());
        return Action::None;
    }
    let Some(id) = app.selected_device().and_then(|d| d["id"].as_str()) else {
        return Action::None;
    };
    match app.current_screen {
        Screen::Input => Action::Post {
            path: "/input/select",
            body: Some(json!({ "source_id": id })),
            done: "Input chosen. To hear it: audio-ninja transport load-input, then p",
        },
        Screen::Output => Action::Post {
            path: "/output/select",
            body: Some(json!({ "device_id": id })),
            done: "Output chosen",
        },
        _ => Action::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(screen: Screen) -> App {
        let mut app = App::new();
        app.current_screen = screen;
        app
    }

    fn press(app: &mut App, code: KeyCode) -> Action {
        on_key(app, KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// The path that a key makes the terminal screens call.
    fn path(app: &mut App, key: char) -> Option<&'static str> {
        match press(app, KeyCode::Char(key)) {
            Action::Post { path, .. } => Some(path),
            _ => None,
        }
    }

    #[test]
    fn p_plays_and_pauses_and_s_stops() {
        let mut app = app(Screen::Transport);
        assert_eq!(path(&mut app, 'p'), Some("/transport/play"));
        app.transport_status = Some(json!({ "transport_state": "Playing" }));
        assert_eq!(path(&mut app, 'p'), Some("/transport/pause"));
        app.transport_status = Some(json!({ "transport_state": "Paused" }));
        assert_eq!(path(&mut app, 'p'), Some("/transport/play"));
        assert_eq!(path(&mut app, 's'), Some("/transport/stop"));
        assert_eq!(app.current_screen, Screen::Transport);
    }

    #[test]
    fn r_refreshes() {
        assert_eq!(
            press(&mut app(Screen::Dashboard), KeyCode::Char('r')),
            Action::Refresh
        );
    }

    #[test]
    fn calibration_keys_work_on_their_screen_only() {
        let mut other = app(Screen::Dashboard);
        assert_eq!(path(&mut other, 'c'), None);
        assert_eq!(path(&mut other, 'a'), None);

        let mut app = app(Screen::Calibration);
        assert_eq!(path(&mut app, 'c'), Some("/calibration/start"));
        assert_eq!(path(&mut app, 'a'), Some("/calibration/apply"));
        app.calibration_status = Some(json!({ "running": true }));
        assert_eq!(path(&mut app, 'c'), Some("/calibration/cancel"));
    }

    #[test]
    fn ctrl_c_quits_and_does_not_calibrate() {
        let mut app = app(Screen::Calibration);
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(on_key(&mut app, key), Action::None);
        assert!(!app.running);
    }

    #[test]
    fn a_key_that_is_let_go_does_nothing() {
        let mut app = app(Screen::Dashboard);
        let mut key = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
        key.kind = KeyEventKind::Release;
        on_key(&mut app, key);
        assert_eq!(app.current_screen, Screen::Dashboard);
    }

    #[test]
    fn a_device_that_cannot_be_used_is_refused() {
        let mut app = app(Screen::Input);
        app.input_devices = Some(json!([{ "id": "system", "available": false }]));
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
        assert!(app.error_message.is_some());
    }

    #[test]
    fn enter_uses_the_marked_device() {
        let mut app = app(Screen::Output);
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
        app.output_devices = Some(json!([{ "id": "output_0" }, { "id": "output_1" }]));
        for _ in 0..5 {
            press(&mut app, KeyCode::Down);
        }
        let Action::Post { path, body, .. } = press(&mut app, KeyCode::Enter) else {
            panic!("no request");
        };
        assert_eq!(path, "/output/select");
        assert_eq!(body, Some(json!({ "device_id": "output_1" })));

        // Another screen starts at its first device.
        press(&mut app, KeyCode::Left);
        app.input_devices = Some(json!([{ "id": "system" }, { "id": "input_0" }]));
        let Action::Post { path, body, .. } = press(&mut app, KeyCode::Enter) else {
            panic!("no request");
        };
        assert_eq!(path, "/input/select");
        assert_eq!(body, Some(json!({ "source_id": "system" })));
    }
}
