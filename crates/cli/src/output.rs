// SPDX-License-Identifier: Apache-2.0

//! `print!` and `eprint!` that don't panic when nobody reads the output.
//!
//! The standard ones do, as in `audio-ninja layout presets | head`: `head`
//! closes its end of the pipe once it has enough lines.

use std::fmt::Arguments;
use std::io::{self, ErrorKind, Write};

/// What a shell shows for a command that SIGPIPE ended, as it ends most
/// commands in this case.
const OUTPUT_CLOSED: i32 = 141;

macro_rules! print {
    ($($arg:tt)*) => { $crate::output::out(format_args!($($arg)*), "") };
}

macro_rules! println {
    () => { $crate::output::out(format_args!(""), "\n") };
    ($($arg:tt)*) => { $crate::output::out(format_args!($($arg)*), "\n") };
}

macro_rules! eprint {
    ($($arg:tt)*) => { $crate::output::note(format_args!($($arg)*), "") };
}

macro_rules! eprintln {
    () => { $crate::output::note(format_args!(""), "\n") };
    ($($arg:tt)*) => { $crate::output::note(format_args!($($arg)*), "\n") };
}

/// Write to the standard output. Without it there is no point in going on.
pub fn out(text: Arguments<'_>, end: &str) {
    match write!(io::stdout(), "{text}{end}") {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::BrokenPipe => std::process::exit(OUTPUT_CLOSED),
        Err(e) => {
            note(format_args!("Error: can't write the output: {e}"), "\n");
            std::process::exit(1)
        }
    }
}

/// Write to the error output: remarks beside the result, so the command goes
/// on when they can't be written.
pub fn note(text: Arguments<'_>, end: &str) {
    let _ = write!(io::stderr(), "{text}{end}");
}
