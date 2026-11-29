//! Turns a stream of pitch readings into notes: when one starts, changes and stops.
//!
//! The tracker sees one [`Reading`] per analysis and holds no buffers, so it's safe on the audio
//! thread. It knows nothing about MIDI channels or transposition: it reports the note it heard.

/// How long a new pitch must hold before a note starts, in seconds.
const CONFIRM_ON_SECONDS: f32 = 0.005;
/// How long a different pitch must hold before a sounding note changes to it. Longer than
/// [`CONFIRM_ON_SECONDS`], so a slide or vibrato doesn't flicker between notes.
const CONFIRM_CHANGE_SECONDS: f32 = 0.010;
/// How long the pitch may stay unclear before the note stops.
const MAX_MISS_SECONDS: f32 = 0.060;
/// How far past the halfway point to the next semitone the pitch must go to count as another
/// note, in semitones. Keeps bends and vibrato on the note that was played.
const NOTE_HYSTERESIS: f32 = 0.2;
/// The gate opens at the threshold and closes this many dB below it.
const GATE_HYSTERESIS_DB: f32 = 6.0;
/// A note this loud (dBFS) or louder gets full velocity.
const FULL_VELOCITY_DB: f32 = -6.0;
/// How quickly the reported bend follows the pitch, per reading.
const BEND_SMOOTHING: f32 = 0.35;

/// What the analyzer measured over one hop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// The pitch as a fractional MIDI note, or `None` when the frame isn't clearly pitched.
    pub midi: Option<f32>,
    /// The input level in dBFS.
    pub level_db: f32,
    /// True when the level jumped during the hop, like a string being plucked.
    pub onset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The level in dBFS below which input counts as silence.
    pub gate_db: f32,
    /// Whether plucking the sounding note again restarts it.
    pub retrigger: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// The sounding note, if any, stopped.
    NoteOff,
    /// A note started. `velocity` runs from 0 to 1.
    NoteOn { note: i32, velocity: f32 },
}

/// The events from one reading: at most a note-off followed by a note-on.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Events {
    list: [Option<Event>; 2],
}

impl Events {
    fn push(&mut self, event: Event) {
        let slot = self.list.iter_mut().find(|e| e.is_none());
        *slot.expect("at most two events per reading") = Some(event);
    }

    pub fn iter(&self) -> impl Iterator<Item = Event> + '_ {
        self.list.iter().flatten().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.list[0].is_none()
    }
}

pub struct NoteTracker {
    confirm_on: u32,
    confirm_change: u32,
    max_misses: u32,

    gate_open: bool,
    current: Option<i32>,
    candidate: Option<i32>,
    candidate_count: u32,
    misses: u32,
    /// Readings left to ignore after a retrigger, while the old note leaves the frame.
    holdoff: u32,
    /// The loudest level since the pluck, for the velocity.
    peak_db: f32,
    /// How far the pitch is from the sounding note, in semitones.
    bend: f32,
}

impl NoteTracker {
    /// `hop_seconds` is the time between readings.
    pub fn new(hop_seconds: f32) -> Self {
        let hops = |seconds: f32| (seconds / hop_seconds).ceil().max(1.0) as u32;
        Self {
            confirm_on: hops(CONFIRM_ON_SECONDS),
            confirm_change: hops(CONFIRM_CHANGE_SECONDS),
            max_misses: hops(MAX_MISS_SECONDS),
            gate_open: false,
            current: None,
            candidate: None,
            candidate_count: 0,
            misses: 0,
            holdoff: 0,
            peak_db: f32::NEG_INFINITY,
            bend: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.gate_open = false;
        self.current = None;
        self.candidate = None;
        self.candidate_count = 0;
        self.misses = 0;
        self.holdoff = 0;
        self.peak_db = f32::NEG_INFINITY;
        self.bend = 0.0;
    }

    /// The note sounding now, as heard.
    pub fn current(&self) -> Option<i32> {
        self.current
    }

    /// How far the pitch is from the sounding note in semitones: positive is sharp.
    pub fn bend(&self) -> f32 {
        self.bend
    }

    /// Feeds one reading. `holdoff` is how many readings to ignore after a retrigger: about half
    /// a frame, so the detector hears the new pluck rather than the note before it.
    pub fn update(&mut self, reading: Reading, settings: &Settings, holdoff: u32) -> Events {
        let mut events = Events::default();

        if self.gate_open {
            self.gate_open = reading.level_db >= settings.gate_db - GATE_HYSTERESIS_DB;
        } else if reading.level_db >= settings.gate_db {
            self.gate_open = true;
            self.peak_db = reading.level_db;
        }
        if !self.gate_open {
            self.stop(&mut events);
            self.candidate = None;
            self.holdoff = 0;
            return events;
        }

        if reading.onset {
            self.peak_db = reading.level_db;
            self.candidate = None;
            if settings.retrigger && self.current.is_some() {
                self.stop(&mut events);
                self.holdoff = holdoff;
            }
        }
        self.peak_db = self.peak_db.max(reading.level_db);

        if self.holdoff > 0 {
            self.holdoff -= 1;
            return events;
        }

        let Some(midi) = reading.midi else {
            self.candidate = None;
            if self.current.is_some() {
                self.misses += 1;
                if self.misses >= self.max_misses {
                    self.stop(&mut events);
                }
            }
            return events;
        };
        self.misses = 0;

        if let Some(current) = self.current {
            let offset = midi - current as f32;
            if offset.abs() <= 0.5 + NOTE_HYSTERESIS {
                self.candidate = None;
                self.bend += (offset - self.bend) * BEND_SMOOTHING;
                return events;
            }
        }

        let note = midi.round() as i32;
        if self.candidate == Some(note) {
            self.candidate_count += 1;
        } else {
            self.candidate = Some(note);
            self.candidate_count = 1;
        }
        let needed = if self.current.is_some() {
            self.confirm_change
        } else {
            self.confirm_on
        };
        if self.candidate_count >= needed {
            let velocity = if self.current.is_some() {
                // A hammer-on or slide: no new pluck, so use the level now.
                velocity(reading.level_db, settings.gate_db)
            } else {
                velocity(self.peak_db, settings.gate_db)
            };
            self.stop(&mut events);
            self.current = Some(note);
            self.candidate = None;
            self.bend = midi - note as f32;
            events.push(Event::NoteOn { note, velocity });
        }
        events
    }

    fn stop(&mut self, events: &mut Events) {
        if self.current.take().is_some() {
            events.push(Event::NoteOff);
        }
        self.misses = 0;
        self.bend = 0.0;
    }
}

/// Maps a level between the gate and [`FULL_VELOCITY_DB`] onto a velocity from 0.1 to 1.
fn velocity(level_db: f32, gate_db: f32) -> f32 {
    let span = (FULL_VELOCITY_DB - gate_db).max(1.0);
    0.1 + 0.9 * ((level_db - gate_db) / span).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOP: f32 = 0.0025;
    const SETTINGS: Settings = Settings {
        gate_db: -50.0,
        retrigger: true,
    };

    fn reading(midi: Option<f32>, level_db: f32) -> Reading {
        Reading {
            midi,
            level_db,
            onset: false,
        }
    }

    /// Feeds `count` copies of `r` and returns every event, in order.
    fn feed(tracker: &mut NoteTracker, r: Reading, count: usize) -> Vec<Event> {
        let mut out = Vec::new();
        for i in 0..count {
            // Only the first reading of a run carries the onset.
            let r = Reading {
                onset: r.onset && i == 0,
                ..r
            };
            out.extend(tracker.update(r, &SETTINGS, 4).iter());
        }
        out
    }

    #[test]
    fn a_steady_pitch_starts_one_note() {
        let mut t = NoteTracker::new(HOP);
        let events = feed(&mut t, reading(Some(40.1), -20.0), 50);
        assert!(
            matches!(events[..], [Event::NoteOn { note: 40, .. }]),
            "{events:?}"
        );
        assert_eq!(t.current(), Some(40));
    }

    #[test]
    fn quiet_input_starts_nothing() {
        let mut t = NoteTracker::new(HOP);
        assert!(feed(&mut t, reading(Some(40.0), -60.0), 50).is_empty());
    }

    #[test]
    fn silence_stops_the_note() {
        let mut t = NoteTracker::new(HOP);
        feed(&mut t, reading(Some(40.0), -20.0), 10);
        // Under the threshold but inside the hysteresis, the note keeps sounding.
        assert!(feed(&mut t, reading(Some(40.0), -53.0), 10).is_empty());
        assert_eq!(feed(&mut t, reading(None, -70.0), 1), [Event::NoteOff]);
    }

    #[test]
    fn losing_the_pitch_stops_the_note_after_a_while() {
        let mut t = NoteTracker::new(HOP);
        feed(&mut t, reading(Some(40.0), -20.0), 10);
        let misses = (MAX_MISS_SECONDS / HOP).ceil() as usize;
        assert!(feed(&mut t, reading(None, -20.0), misses - 1).is_empty());
        assert_eq!(feed(&mut t, reading(None, -20.0), 1), [Event::NoteOff]);
    }

    #[test]
    fn a_bend_or_vibrato_stays_on_the_note() {
        let mut t = NoteTracker::new(HOP);
        feed(&mut t, reading(Some(45.0), -20.0), 10);
        let mut events = Vec::new();
        for i in 0..200 {
            let wobble = 0.6 * (i as f32 * 0.2).sin();
            events.extend(feed(&mut t, reading(Some(45.0 + wobble), -20.0), 1));
        }
        assert!(events.is_empty(), "{events:?}");
        assert!(t.bend().abs() <= 0.7);
    }

    #[test]
    fn a_hammer_on_changes_the_note() {
        let mut t = NoteTracker::new(HOP);
        feed(&mut t, reading(Some(45.0), -20.0), 10);
        let events = feed(&mut t, reading(Some(47.0), -24.0), 10);
        assert!(
            matches!(events[..], [Event::NoteOff, Event::NoteOn { note: 47, .. }]),
            "{events:?}"
        );
    }

    #[test]
    fn a_re_pluck_restarts_the_note() {
        let mut t = NoteTracker::new(HOP);
        feed(&mut t, reading(Some(45.0), -30.0), 10);
        let pluck = Reading {
            onset: true,
            ..reading(Some(45.0), -15.0)
        };
        let events = feed(&mut t, pluck, 20);
        assert!(
            matches!(events[..], [Event::NoteOff, Event::NoteOn { note: 45, .. }]),
            "{events:?}"
        );
    }

    #[test]
    fn retrigger_can_be_turned_off() {
        let mut t = NoteTracker::new(HOP);
        let settings = Settings {
            retrigger: false,
            ..SETTINGS
        };
        for _ in 0..10 {
            t.update(reading(Some(45.0), -30.0), &settings, 4);
        }
        let pluck = Reading {
            onset: true,
            ..reading(Some(45.0), -15.0)
        };
        assert!(t.update(pluck, &settings, 4).is_empty());
    }

    #[test]
    fn louder_plucks_get_higher_velocity() {
        let velocity_at = |level_db| {
            let mut t = NoteTracker::new(HOP);
            match feed(&mut t, reading(Some(40.0), level_db), 10)[..] {
                [Event::NoteOn { velocity, .. }] => velocity,
                ref other => panic!("{other:?}"),
            }
        };
        let (soft, loud) = (velocity_at(-40.0), velocity_at(-10.0));
        assert!(soft < loud, "{soft} vs {loud}");
        assert!((0.1..=1.0).contains(&soft) && (0.1..=1.0).contains(&loud));
    }
}
