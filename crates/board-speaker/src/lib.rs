// SPDX-License-Identifier: Apache-2.0

//! A network speaker for small boards such as the ESP32: everything except the hardware.
//!
//! Nothing here opens a socket, reads a clock or touches a pin. The firmware (`firmware/esp32-speaker/`) hands in what
//! arrived and what time it is, and sends and plays what it gets back. So all of it runs, and is tested, on a computer.
//!
//! - [`session`] talks to the daemon, and [`sync`] keeps the clock in step with the daemon's.
//! - [`decoder`] makes samples of packets, and [`playout`] puts each one where it is due.
//! - [`discovery`] finds the daemon.
//! - [`settings`] and [`portal`] are the setup page.

pub mod decoder;
pub mod discovery;
pub mod playout;
pub mod portal;
pub mod session;
pub mod settings;
pub mod sync;

/// Left and right.
pub type Frame = [i16; 2];
