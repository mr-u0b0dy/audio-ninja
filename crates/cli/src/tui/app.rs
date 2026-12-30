// SPDX-License-Identifier: Apache-2.0

//! Application state for the TUI

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Screen {
    Dashboard,
    Speakers,
    Layout,
    Transport,
    Input,
    Output,
    Calibration,
}

#[derive(Debug)]
pub struct App {
    pub running: bool,
    pub current_screen: Screen,
    pub status: Option<Value>,
    pub speakers: Option<Value>,
    pub layout: Option<Value>,
    pub transport_status: Option<Value>,
    /// `GET /now-playing`.
    pub now_playing: Option<Value>,
    pub input_devices: Option<Value>,
    pub input_status: Option<Value>,
    pub output_devices: Option<Value>,
    pub output_status: Option<Value>,
    pub calibration_status: Option<Value>,
    pub stats: Option<Value>,
    /// What went wrong with the last key, until the next one.
    pub error_message: Option<String>,
    /// What the last key did, until the next one.
    pub notice: Option<String>,
    /// The marked device on the Input and Output screens.
    pub selected_index: usize,
    /// The daemon's event stream is open, so nothing is polled.
    pub events_live: bool,
}

impl App {
    pub fn new() -> Self {
        Self {
            running: true,
            current_screen: Screen::Dashboard,
            status: None,
            speakers: None,
            layout: None,
            transport_status: None,
            now_playing: None,
            input_devices: None,
            input_status: None,
            output_devices: None,
            output_status: None,
            calibration_status: None,
            stats: None,
            error_message: None,
            notice: None,
            selected_index: 0,
            events_live: false,
        }
    }

    pub fn quit(&mut self) {
        self.running = false;
    }

    pub fn next_screen(&mut self) {
        self.selected_index = 0;
        self.current_screen = match self.current_screen {
            Screen::Dashboard => Screen::Speakers,
            Screen::Speakers => Screen::Layout,
            Screen::Layout => Screen::Transport,
            Screen::Transport => Screen::Input,
            Screen::Input => Screen::Output,
            Screen::Output => Screen::Calibration,
            Screen::Calibration => Screen::Dashboard,
        };
    }

    pub fn previous_screen(&mut self) {
        self.selected_index = 0;
        self.current_screen = match self.current_screen {
            Screen::Dashboard => Screen::Calibration,
            Screen::Speakers => Screen::Dashboard,
            Screen::Layout => Screen::Speakers,
            Screen::Transport => Screen::Layout,
            Screen::Input => Screen::Transport,
            Screen::Output => Screen::Input,
            Screen::Calibration => Screen::Output,
        };
    }

    /// The devices of the Input or Output screen, if they are known.
    pub fn devices(&self) -> Option<&Vec<Value>> {
        match self.current_screen {
            Screen::Input => self.input_devices.as_ref()?.as_array(),
            Screen::Output => self.output_devices.as_ref()?.as_array(),
            _ => None,
        }
    }

    pub fn selected_device(&self) -> Option<&Value> {
        let devices = self.devices()?;
        devices.get(self.selected_index.min(devices.len().checked_sub(1)?))
    }

    pub fn next_item(&mut self) {
        let last = self.devices().map_or(0, |d| d.len().saturating_sub(1));
        self.selected_index = (self.selected_index + 1).min(last);
    }

    pub fn previous_item(&mut self) {
        self.selected_index = self.selected_index.saturating_sub(1);
    }

    pub fn is_playing(&self) -> bool {
        let status = self.transport_status.as_ref();
        status.is_some_and(|s| s["transport_state"] == "Playing")
    }

    pub fn is_calibrating(&self) -> bool {
        let status = self.calibration_status.as_ref();
        status.is_some_and(|s| s["running"] == true)
    }

    pub fn clear_message(&mut self) {
        self.error_message = None;
        self.notice = None;
    }

    pub fn set_error(&mut self, error: String) {
        self.error_message = Some(error);
    }
}
