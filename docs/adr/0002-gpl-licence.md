---
status: accepted (built)
---

# GPL-3.0-or-later licence

nih-plug itself is ISC-licensed, but the VST3 bindings behind `nih_export_vst3!()` are GPLv3, so any VST3 build has to be GPL-compatible. The project is GPL-3.0-or-later, like the tuner it was copied from.

## Consequences

- A new dependency needs a GPL-compatible licence.
- Selling a closed-source build would mean writing new VST3 bindings or leaving nih-plug.
