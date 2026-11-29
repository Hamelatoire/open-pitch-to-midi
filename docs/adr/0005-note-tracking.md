---
status: accepted (built)
---

# How readings become notes

The detector gives a pitch, or none, every 2.5 ms. `src/tracker.rs` turns those readings into note-ons and note-offs:

- **Gate:** nothing plays below the gate level. It closes 6 dB below where it opens, so a note doesn't chatter as it decays past the threshold.
- **Start:** a note starts once the same semitone has been read for 5 ms, so one stray reading can't start a note.
- **Change:** a sounding note changes only when the pitch is more than 0.7 semitones away (the halfway point plus 0.2 of hysteresis) for 10 ms. Bends and vibrato stay on the note that was played, and pitch bend can follow them.
- **Stop:** the note stops when the gate closes, or when the pitch has been unclear for 60 ms.
- **Re-pluck:** a pluck is the fast envelope (1 ms attack) rising 4 dB above a 100 ms smoothing of itself. Plucking the sounding note again stops it, waits half a frame so the detector hears the new pluck rather than the old note, then starts it again. The slow envelope follows the fast one rather than the signal, so the two agree while a note rings and the detector re-arms between plucks.
- **Velocity:** the loudest level since the pluck, mapped from the gate up to -6 dBFS.

## Considered Options

- **A spectral-flux onset detector:** better at soft re-plucks, but it needs its own FFT every hop. A level jump catches the plucks that matter, and the tests cover a re-pluck after the note has decayed by 6 dB.
- **Retriggering on every pitch change:** simpler, but a hammer-on or slide would read as a new pluck, at the old pluck's velocity.

## Consequences

- A re-pluck softer than the note still ringing isn't heard as a pluck. The note keeps sounding without a new note-on.
- The thresholds are constants in `src/tracker.rs` and `src/analyzer.rs`, tested on synthetic plucks in `src/converter.rs`. Change them there and rerun `cargo test --lib`.
