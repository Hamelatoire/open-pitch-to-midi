---
status: proposed
---

# Audio Unit and AAX builds, later

The tuner wraps its CLAP as an Audio Unit and an AAX plugin with clap-wrapper. Pitch to MIDI doesn't yet, because sending MIDI changes what each format needs:

- **Audio Unit:** an effect that sends MIDI must be a music effect (`aumf`) rather than a plain effect (`aufx`), and Logic routes a plugin's MIDI output differently from other hosts. It needs testing in Logic before it ships.
- **AAX:** Pro Tools takes MIDI out of a plugin only through a MIDI output node, which clap-wrapper's AAX support would have to provide. It also needs the AAX SDK and PACE signing, like the tuner.

## Consequences

- macOS users get VST3 and CLAP only.
- Adding either format means new steps in `.github/workflows/build.yml`, and an ADR replacing this one.
