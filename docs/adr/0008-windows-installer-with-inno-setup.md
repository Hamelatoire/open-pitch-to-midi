---
status: accepted (built)
---

# A Windows installer built with Inno Setup

Copying bundles into `C:\Program Files\Common Files` needs administrator rights and knowing the folders, so Windows releases include an installer, the same as the tuner's: Inno Setup, with a checkbox per format. Its `AppId` is its own, so it installs and uninstalls apart from the tuner.

## Considered Options

- **WiX or MSIX:** more Windows-native, but much more to write and maintain for two bundles.
- **Zips only:** what Linux and macOS get, but most Windows users expect an installer.

## Consequences

- The `AppId` in `installer/windows/pitch-to-midi.iss` is permanent. Windows uses it to find the installed copy to upgrade or uninstall.
- The installer isn't signed, so SmartScreen warns about it.
