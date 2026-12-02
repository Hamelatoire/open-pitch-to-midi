# Pitch to MIDI

A plugin that turns a guitar or bass into a MIDI controller. Put it on your instrument's track,
and the notes you play come out as MIDI to drive a synth. It's in VST3 and CLAP formats, written
in Rust with [nice-plug](https://codeberg.org/RustAudio/nice-plug) and egui.

<img src="docs/screenshots/plugin.png" alt="The plugin set to the guitar range, waiting for a note" width="480">

- Monophonic: one note at a time, from a 5-string bass's low B up to the top of a guitar neck.
- Pick a range to trade latency for low notes: about 36 ms from a guitar's low D, 86 ms from a
  bass's low B.
- Starts a note when you pluck, changes it on hammer-ons and slides, and starts it again when you
  pick the same note twice.
- Velocity follows how hard you play, with adjustable sensitivity.
- Optional pitch bend that follows your bends and vibrato, with a bend range to match the synth.
- Transpose by up to three octaves, and pick the MIDI channel.
- Passes your guitar through, or mutes it so only the synth is heard.

## Hosts

The plugin is an audio effect that sends MIDI, so the host has to route MIDI out of an effect.
Reaper and Bitwig do: route the plugin's MIDI output to a synth track. Ableton Live doesn't take
MIDI from audio effects. To play a synth in Live, run the standalone app (below) with its MIDI
output on a virtual MIDI port, such as [loopMIDI](https://www.tobias-erichsen.de/software/loopmidi.html)
on Windows or the IAC Driver on macOS, and turn that port on as a MIDI input in Live.

## How it works

`src/pitch.rs` finds the pitch with the McLeod Pitch Method, copied from
[Open Guitar Tuner](https://github.com/hamelatoire-plugins/open-guitar-tuner). The frame holds 2.5
periods of the chosen range's lowest note, so a higher range means less latency.
`src/analyzer.rs` measures it 400 times a second and finds plucks from the level.
`src/tracker.rs` turns those readings into notes, and `src/lib.rs` sends them as MIDI with the
right timing in the block. `src/converter.rs` joins the analyzer and the tracker, and holds the
tests that play synthetic plucks through both.

Every buffer is allocated before playback starts, so the audio thread never allocates.

Decisions behind the design, and the alternatives that were turned down, are recorded in
[`docs/adr/`](docs/adr). Check there before changing how something works. An ADR marked
`proposed` isn't built on `main` yet.

## Building

```sh
cargo xtask bundle pitch_to_midi --release
```

This writes `target/bundled/Pitch to MIDI.vst3` and `target/bundled/Pitch to MIDI.clap`. On
Windows, copy them to `C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP`,
or use the installer below.

Every push to `main` and every pull request is built for Windows, Linux and macOS
(universal: Apple Silicon and Intel) by `.github/workflows/build.yml`. The bundles are
attached to each run as artifacts. A pull request that only changes the website or
documentation (`site/`, `docs/`, `.claude/`, `.github/workflows/pages.yml` or any `.md` file)
skips the build steps, so its required checks pass at once.

The macOS builds aren't signed, so macOS blocks them at first. After copying them to
`~/Library/Audio/Plug-Ins/VST3` and `~/Library/Audio/Plug-Ins/CLAP`, clear the quarantine flag:

```sh
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/Pitch\ to\ MIDI.vst3 ~/Library/Audio/Plug-Ins/CLAP/Pitch\ to\ MIDI.clap
```

There's no Audio Unit or AAX build yet. See
[ADR 0009](docs/adr/0009-audio-unit-and-aax-later.md).

There's also a standalone app:

```sh
cargo run --release --bin pitch-to-midi-standalone -- --input-device "" --midi-output ""
```

An empty `--input-device` or `--midi-output` lists the available inputs or MIDI outputs. Pass one
of the names to play through it, or to send the notes to it.

### Installing on Windows with the wizard

Download `open-pitch-to-midi-<version>-windows-setup.exe` from the
[latest release](https://github.com/hamelatoire-plugins/open-pitch-to-midi/releases/latest) and run it.
It asks for administrator rights, then has a checkbox for each format: VST3 goes to
`C:\Program Files\Common Files\VST3` and CLAP to `C:\Program Files\Common Files\CLAP`. Run it again
to update. A host with the plugin loaded locks its file, so close your DAW first or let the wizard
close it. To remove the plugins, uninstall Pitch to MIDI from Settings > Apps > Installed apps.

The installer isn't signed, so SmartScreen may warn about it. Choose "More info", then "Run anyway".

To build the installer yourself, install [Inno Setup](https://jrsoftware.org/isinfo.php) 6
(`choco install innosetup` or `winget install JRSoftware.InnoSetup`), bundle the plugin, then run
`installer/windows/build.ps1`:

```powershell
cargo xtask bundle pitch_to_midi --release
./installer/windows/build.ps1
```

It writes the installer to `target/installer/`.

### Installing on macOS with the installer

Download `open-pitch-to-midi-<version>-macos.pkg` from the
[latest release](https://github.com/hamelatoire-plugins/open-pitch-to-midi/releases/latest) and open it.
Choose **Customize** to untick formats. The plugin (universal: Apple Silicon and Intel) goes to
`/Library/Audio/Plug-Ins/VST3` and `.../CLAP`,
so the installer asks for an administrator password. Open a newer one to update.

The package isn't signed or notarized yet, so macOS refuses to open it at first:

- **macOS 15 Sequoia and later:** click **Done**, open **System Settings → Privacy & Security**,
  scroll down to the message about the package and click **Open Anyway**, then confirm with your
  password.
- **macOS 14 and earlier:** Control-click (or right-click) the package in Finder, choose
  **Open**, then **Open** again in the dialog.

Plugins installed by the package aren't quarantined, so they load without the `xattr` step the
zip needs. If you copied the plugin to `~/Library/Audio/Plug-Ins` before, delete that copy so
your host doesn't list it twice. macOS has no uninstaller for packages: to remove the plugin,
delete its bundles from the folders above, then forget its receipts:

```sh
pkgutil --pkgs | grep com.hamelatoire.open-pitch-to-midi
sudo pkgutil --forget com.hamelatoire.open-pitch-to-midi.vst3   # and .clap
```

To build the package yourself on a Mac, bundle the plugin as above, then run
`./installer/macos/build.sh`. It writes the package to `target/installer/`. See
[ADR 0011](docs/adr/0011-macos-installer-with-pkgbuild.md). The script takes the bundle name from
`bundler.toml` and the version from `Cargo.toml`.

## Tests

```sh
cargo test --lib
```

The tests play synthetic plucked strings through the detector and the note tracker: every guitar
string, a low B on bass, a bass line, a repeated note, a held note, soft and hard plucks, and
input below the gate. They check which notes start, that every note stops, the latency, and that
converting audio never allocates.

## Releases

To publish a [release](https://github.com/hamelatoire-plugins/open-pitch-to-midi/releases), add a label to
the pull request before merging it:

| Label           | Example       |
| --------------- | ------------- |
| `release:patch` | 0.1.4 → 0.1.5 |
| `release:minor` | 0.1.4 → 0.2.0 |
| `release:major` | 0.1.4 → 1.0.0 |

A merge without one of these labels publishes nothing. The release has the VST3 and CLAP bundles
for Windows, Linux and macOS attached, plus the Windows and macOS installers. To publish a specific version,
push a tag such as `v0.2.0`. See [ADR 0007](docs/adr/0007-release-label-on-the-pull-request.md).

After a release, run `/update-website` in Claude Code. The skill in
`.claude/skills/update-website/` compares the site in `site/` with what the release contains, then
opens a pull request for whatever is out of date.

## Licence

GPL-3.0-or-later; see `COPYING`.
