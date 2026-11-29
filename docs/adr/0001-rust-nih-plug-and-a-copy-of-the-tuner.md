---
status: accepted (built); the framework is superseded by ADR 0010
---

# Rust and nih-plug, starting from a copy of Open Guitar Tuner

Pitch to MIDI is built the same way as [Open Guitar Tuner](https://github.com/hamelatoire-plugins/open-guitar-tuner): Rust, [nih-plug](https://github.com/robbert-vdh/nih-plug) for the VST3 and CLAP wrappers, and egui for the editor. Both plugins are by the same author, so the McLeod pitch detector in `src/pitch.rs` was copied from the tuner rather than shared through a crate. The copy has already diverged: the tuner fixes its frame at 25 Hz for accuracy, and this plugin sizes the frame from the lowest note expected, for latency ([ADR 0003](0003-frame-size-set-by-the-range.md)).

## Considered Options

- **A crate shared by both repositories:** one copy of the detector, but every change would have to suit both plugins and be released twice in step. The detector is about 200 lines.
- **A second plugin in the tuner's repository:** one CI and one release, but the two plugins would have to release together, and the tuner's release labels, website and installer all assume one plugin.

## Consequences

- A fix to the detector in one repository has to be copied to the other by hand.
- nih-plug is pinned to the same git revision as the tuner, so both plugins build with the same wrapper.
