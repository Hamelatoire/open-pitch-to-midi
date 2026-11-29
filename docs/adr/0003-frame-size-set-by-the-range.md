---
status: accepted (built)
---

# The lowest note sets the frame size, and so the latency

The McLeod Pitch Method needs a frame of about 2.5 periods of the lowest note it can find. The tuner sizes it for 25 Hz, which is 100 ms: fine for tuning, far too slow to play a synth with. Here the player picks a range, and its lowest note sets the frame:

| Range              | Lowest note | Frame (about the latency) |
| ------------------ | ----------- | ------------------------- |
| Bass, from low B   | B0, 30.9 Hz | 86 ms                     |
| Bass, from low D   | D1, 36.7 Hz | 71 ms                     |
| Guitar, from low B | B1, 61.7 Hz | 43 ms                     |
| Guitar, from low D | D2, 73.4 Hz | 36 ms                     |

Every range's detector is allocated when the sample rate is set, so switching range while playing never allocates.

## Considered Options

- **One frame for every instrument:** simple, but a guitarist would pay a bass's latency for nothing.
- **A short frame that grows when it hears a low note:** lower latency on high notes, but low notes would still wait for the long frame, and the detector would have to switch frames mid-note.
- **Reading only the first period after the pluck:** less latency again, but much less reliable on bass, where the attack is mostly harmonics.

## Consequences

- Notes below the chosen range are read an octave high or not at all.
- The editor shows the chosen range's latency, so the trade-off is visible.
