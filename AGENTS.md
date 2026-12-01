# Pitch to MIDI

A plugin (VST3 and CLAP) that turns a guitar or bass into a MIDI controller, in Rust, built with nice-plug and egui. `README.md` covers the features, how to build it and the release process. `docs/adr/` records why things are the way they are: read the ADR before changing what it covers. An ADR marked `proposed` isn't built on `main`.

## Commands

```sh
cargo test --lib                              # detection and note tracking on synthetic plucks
cargo xtask bundle pitch_to_midi --release    # target/bundled/Pitch to MIDI.vst3 and .clap
cargo run --release --bin pitch-to-midi-standalone -- --input-device ""
```

Check changes to the editor or the MIDI output in a host that takes MIDI from an audio effect, such as Reaper or Bitwig, since the tests only cover detection and note tracking.

## Rules the code depends on

- **Real-time safe `process`:** the analyzer runs on the audio thread (ADR 0004). Allocate every buffer when the sample rate is set. `assert_process_allocs` fails debug builds that allocate in `process`, and the test `pushing_samples_never_allocates` checks the converter the same way. Add new per-sample work inside that test's loop.
- **Note tracking is tuned by tests:** the thresholds in `src/tracker.rs` and `src/analyzer.rs` (ADR 0005) are checked against synthetic plucks in `src/converter.rs`. Run `cargo test --lib` after changing any of them.
- **Saved identities are permanent:** hosts save the parameter `#[id]`s, the `Range` variant `#[id]`s, `CLAP_ID` and `VST3_CLASS_ID` in users' projects, Windows keys the installer on its `AppId` and macOS the package on its identifiers (ADR 0011). Renaming one breaks every saved session or install, so add new ones beside the old ones.
- **GPL-3.0-or-later:** the project's licence (ADR 0002). A new dependency needs a GPL-compatible licence.
- **The detector is a copy:** `src/pitch.rs` came from Open Guitar Tuner (ADR 0001). A fix to it may belong in the tuner too.

## Pull requests

- `main` only accepts pull requests, and a ruleset requires the checks `Build windows`, `Build linux` and `Build macos-universal` by name. Renaming the build job in `.github/workflows/build.yml` means updating the ruleset.
- A merged pull request publishes a release only when it has a `release:patch`, `release:minor` or `release:major` label (ADR 0007). Leave the label to the user unless they name one.
- Commit with the GitHub noreply address. The repository is public, so personal email addresses, local paths and credentials stay out of commits.
- Stage files by exact path.
- Show visible changes with screenshots in the pull request description. For changes with nothing visible, say so instead.
- After a release, `/update-website` brings `site/` up to date with it.
