//! Measures the pitch, level and plucks of the input, many times a second.

use crate::pitch::{PitchDetector, MAX_FREQ};
use crate::tracker::Reading;
use nice_plug::prelude::Enum;
use nice_plug::util;

/// How often the pitch is measured. Often enough that waiting for the next analysis adds little
/// to the frame's latency.
const ANALYSES_PER_SECOND: f32 = 400.0;
/// Readings below this clarity count as unpitched.
pub const MIN_CLARITY: f32 = 0.8;
/// Frames quieter than this aren't worth analysing.
const FLOOR_DB: f32 = -80.0;

/// The envelope followers that find plucks: a fast one that jumps with the pick, and a slow one
/// that smooths the fast one, so the two agree while a note rings (within about 1.5 dB on a low
/// B). The fast release is long enough that a low B's own cycles ripple it by under 3 dB, so the
/// waveform doesn't read as plucks.
const FAST_ATTACK_SECONDS: f32 = 0.001;
const FAST_RELEASE_SECONDS: f32 = 0.100;
const SLOW_SECONDS: f32 = 0.100;
/// A pluck is the fast envelope rising this far above the slow one. Low enough to catch a note
/// picked again after it has decayed by half.
const ONSET_RISE_DB: f32 = 4.0;
/// After a pluck, the fast envelope must settle back to within this of the slow one before
/// another pluck counts.
const ONSET_REARM_DB: f32 = 2.5;

/// The lowest note the player expects. A higher floor means a shorter frame and less latency.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    #[id = "bass-b0"]
    #[name = "Bass, from low B"]
    BassFromB0,
    #[id = "bass-d1"]
    #[name = "Bass, from low D"]
    BassFromD1,
    #[id = "guitar-b1"]
    #[name = "Guitar, from low B"]
    GuitarFromB1,
    #[id = "guitar-d2"]
    #[name = "Guitar, from low D"]
    GuitarFromD2,
}

impl Range {
    const ALL: [Range; 4] = [
        Range::BassFromB0,
        Range::BassFromD1,
        Range::GuitarFromB1,
        Range::GuitarFromD2,
    ];

    /// A little below the range's lowest note: B0 (30.9 Hz), D1 (36.7 Hz), B1 (61.7 Hz) and D2
    /// (73.4 Hz).
    pub fn min_freq(self) -> f32 {
        match self {
            Range::BassFromB0 => 29.0,
            Range::BassFromD1 => 35.0,
            Range::GuitarFromB1 => 58.0,
            Range::GuitarFromD2 => 70.0,
        }
    }
}

/// A one-pole follower with separate attack and release times.
struct Envelope {
    attack: f32,
    release: f32,
    value: f32,
}

impl Envelope {
    fn new(sample_rate: f32, attack_seconds: f32, release_seconds: f32) -> Self {
        let coeff = |seconds: f32| (-1.0 / (seconds * sample_rate)).exp();
        Self {
            attack: coeff(attack_seconds),
            release: coeff(release_seconds),
            value: 0.0,
        }
    }

    fn push(&mut self, x: f32) -> f32 {
        let x = x.abs();
        let coeff = if x > self.value {
            self.attack
        } else {
            self.release
        };
        self.value = coeff * self.value + (1.0 - coeff) * x;
        self.value
    }
}

/// Keeps the most recent input and measures it every hop. Allocates only in
/// [`new()`][Self::new()], so [`push()`][Self::push()] is safe on the audio thread.
pub struct Analyzer {
    sample_rate: f32,
    /// One detector per [`Range`], in [`Range::ALL`] order, so switching range never allocates.
    detectors: Vec<PitchDetector>,
    /// The last samples as a circular buffer, as long as the longest frame. `ring_pos` is the
    /// oldest sample.
    ring: Vec<f32>,
    ring_pos: usize,
    /// The newest frame in order, handed to the detector.
    frame: Vec<f32>,
    hop: usize,
    since_analysis: usize,

    fast: Envelope,
    slow: Envelope,
    onset_armed: bool,
    onset_in_hop: bool,
    hop_peak: f32,
}

impl Analyzer {
    pub fn new(sample_rate: f32) -> Self {
        let detectors: Vec<_> = Range::ALL
            .iter()
            .map(|r| PitchDetector::new(sample_rate, r.min_freq()))
            .collect();
        let longest = detectors.iter().map(|d| d.size()).max().unwrap_or(1);
        Self {
            sample_rate,
            detectors,
            ring: vec![0.0; longest],
            ring_pos: 0,
            frame: vec![0.0; longest],
            hop: (sample_rate / ANALYSES_PER_SECOND).round().max(1.0) as usize,
            since_analysis: 0,
            fast: Envelope::new(sample_rate, FAST_ATTACK_SECONDS, FAST_RELEASE_SECONDS),
            slow: Envelope::new(sample_rate, SLOW_SECONDS, SLOW_SECONDS),
            onset_armed: true,
            onset_in_hop: false,
            hop_peak: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.since_analysis = 0;
        self.fast.value = 0.0;
        self.slow.value = 0.0;
        self.onset_armed = true;
        self.onset_in_hop = false;
        self.hop_peak = 0.0;
    }

    /// The time between readings in seconds.
    pub fn hop_seconds(&self) -> f32 {
        self.hop as f32 / self.sample_rate
    }

    /// How many readings fit in half of `range`'s frame.
    pub fn half_frame_hops(&self, range: Range) -> u32 {
        (self.detector(range).size() / 2 / self.hop) as u32
    }

    /// The frame length for `range` in seconds: roughly the latency before a note sounds.
    pub fn frame_seconds(&self, range: Range) -> f32 {
        self.detector(range).size() as f32 / self.sample_rate
    }

    fn detector(&self, range: Range) -> &PitchDetector {
        &self.detectors[range.to_index()]
    }

    /// Adds one mono sample. Returns a reading at the end of every hop.
    pub fn push(&mut self, sample: f32, range: Range) -> Option<Reading> {
        self.ring[self.ring_pos] = sample;
        self.ring_pos = (self.ring_pos + 1) % self.ring.len();

        let fast = self.fast.push(sample);
        let slow = self.slow.push(fast);
        let rise_db = util::gain_to_db(fast) - util::gain_to_db(slow);
        if self.onset_armed && rise_db >= ONSET_RISE_DB {
            self.onset_armed = false;
            self.onset_in_hop = true;
        } else if !self.onset_armed && rise_db <= ONSET_REARM_DB {
            self.onset_armed = true;
        }
        self.hop_peak = self.hop_peak.max(fast);

        self.since_analysis += 1;
        if self.since_analysis < self.hop {
            return None;
        }
        self.since_analysis = 0;

        let level_db = util::gain_to_db(self.hop_peak);
        let onset = self.onset_in_hop;
        self.hop_peak = 0.0;
        self.onset_in_hop = false;

        let midi = if level_db > FLOOR_DB {
            self.detect(range)
        } else {
            None
        };
        Some(Reading {
            midi,
            level_db,
            onset,
        })
    }

    fn detect(&mut self, range: Range) -> Option<f32> {
        let index = range.to_index();
        let size = self.detectors[index].size();
        let len = self.ring.len();
        // The newest `size` samples, oldest first.
        let start = (self.ring_pos + len - size) % len;
        let frame = &mut self.frame[..size];
        if start + size <= len {
            frame.copy_from_slice(&self.ring[start..start + size]);
        } else {
            let first = len - start;
            frame[..first].copy_from_slice(&self.ring[start..]);
            frame[first..].copy_from_slice(&self.ring[..size - first]);
        }

        let pitch = self.detectors[index].detect(frame)?;
        if pitch.clarity < MIN_CLARITY || pitch.freq > MAX_FREQ {
            return None;
        }
        Some(69.0 + 12.0 * (pitch.freq / 440.0).log2())
    }
}
