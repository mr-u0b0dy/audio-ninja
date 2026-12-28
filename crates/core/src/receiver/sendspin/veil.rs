// SPDX-License-Identifier: Apache-2.0

//! Holds back what servers play and show while the player pairs. Otherwise
//! a server could speak or show a code of its own, for the user to type
//! into it (the specification's "Forged emission").

use super::super::TrackInfo;
use super::Event;
use crate::artwork::Artwork;

/// Silence in place of sound, and no title and cover, while it is held.
#[derive(Default)]
pub struct Veil {
    held: bool,
    track: TrackInfo,
    artwork: Option<Artwork>,
}

impl Veil {
    /// What of `events` gets through, now that it is `held` or not.
    pub fn pass(&mut self, held: bool, events: Vec<Event>) -> Vec<Event> {
        let mut out = Vec::with_capacity(events.len());
        let shows = self.track != TrackInfo::default() || self.artwork.is_some();
        if held != self.held && shows {
            out.push(Event::Track(if held {
                TrackInfo::default()
            } else {
                self.track.clone()
            }));
            out.push(Event::Artwork(if held {
                None
            } else {
                self.artwork.clone()
            }));
        }
        self.held = held;
        for mut e in events {
            match &mut e {
                // It stays in step, unheard.
                Event::Frames(f) if held => f.fill(0.0),
                Event::Track(t) => self.track = t.clone(),
                Event::Artwork(a) => self.artwork = a.clone(),
                _ => {}
            }
            if !(held && matches!(e, Event::Track(_) | Event::Artwork(_))) {
                out.push(e);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nothing_of_a_server_gets_through_while_it_is_held() {
        let track = |t: &str| {
            Event::Track(TrackInfo {
                title: Some(t.into()),
                ..TrackInfo::default()
            })
        };
        let none = Event::Track(TrackInfo::default());
        let mut v = Veil::default();
        let sound = vec![Event::Frames(vec![0.5; 4]), track("One")];
        assert_eq!(v.pass(false, sound.clone()), sound);
        assert_eq!(v.pass(true, vec![]), [none, Event::Artwork(None)]);
        let e = vec![
            Event::Frames(vec![0.5; 4]),
            track("Code: 123456"),
            Event::Stop,
        ];
        assert_eq!(v.pass(true, e), [Event::Frames(vec![0.0; 4]), Event::Stop]);
        assert_eq!(
            v.pass(false, vec![]),
            [track("Code: 123456"), Event::Artwork(None)]
        );
        assert!(v.pass(false, vec![]).is_empty());
    }
}
