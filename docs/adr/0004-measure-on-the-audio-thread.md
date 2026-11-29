---
status: accepted (built)
---

# Pitch is measured on the audio thread, 400 times a second

Notes have to come out with the audio, at the right sample, so the analysis runs inside `process`. It measures every 2.5 ms, so waiting for the next measurement adds little to the frame's latency ([ADR 0003](0003-frame-size-set-by-the-range.md)). Each measurement is one FFT of up to about 8,000 samples. Unlike the tuner, it measures whether or not the window is open, because the notes are the output.

It stays real-time safe because the analyzer allocates everything when the sample rate is set. nice-plug's `assert_process_allocs` fails debug builds that allocate during `process`, and the test `pushing_samples_never_allocates` runs real audio through the same check.

## Consequences

- Nothing added to the analyzer's or tracker's per-sample path may allocate, lock or block.
- If the analysis grows (more detectors, a bigger frame), measuring less often is the first lever, at the price of latency.
