# Tontools

A free desktop toolbox for the **Elektron Tonverk**, for Windows, macOS and Linux. It builds multi-sampled instruments
from a VST rendered in your DAW, shapes them (loops, velocity layers, tuning, levels), draws drum kits from your
one-shots, and looks after the Tonverk's SD card: health check, sample browser, storage report, projects, clean up,
48 kHz conversion, backup and project sharing.

Everything runs locally: no data leaves your computer, and the card is only written to when you ask.

![Tontools Home](docs/images/home.png)

**[Download the latest version](https://github.com/tomcodes/tontools/releases/latest)**: `.exe` or `.msi` for Windows,
`.dmg` for macOS (Apple Silicon and Intel), `.AppImage`, `.deb` or `.rpm` for Linux.
See [Getting started](docs/getting-started.md) for installing (macOS needs one extra step) and finding your way around.

## Tools

The full documentation is in [docs](docs/README.md).

### Multi-samples

- **[New Multi-sample](docs/new-multi-sample.md)**: from a VST in your DAW to a multi-sample on the card. Plan the key
  range, velocity layers and timing; drag the MIDI file into your DAW and render it; Tontools slices the render into
  one sample per note and velocity and writes the `.elmulti`.
- **[Edit](docs/edit.md)**: loop points by hand or found automatically, velocity layer thresholds, tuning and level
  check, played live from the computer or a MIDI keyboard. With **Normalize** (the loudest peak brought to a target,
  per velocity layer or whole) and **Lighter copy** (fewer key zones and layers, without rendering again).
- **[Preview](docs/preview.md)**: plays a multi-sample through ready-made note sequences, exports the result as WAV.

### Drum kits

- **[Kit Generator](docs/kit-generator.md)**: draws drum kits at random from the one-shots on the card, plays them,
  replaces or locks a pad, saves a kit as a drum set.

### SD card: inspect (read only)

- **[Health Check](docs/health-check.md)**: missing samples, unreadable projects and files, files not at 48 kHz, junk,
  and the audio nothing uses. Each finding links to the tool that fixes it.
- **[Samples](docs/samples.md)**: browse and play every sample and preset on the card, like Ableton Live's browser.
- **[Storage Report](docs/storage-report.md)**: a treemap of what takes up space.
- **[Projects](docs/projects.md)**: what a project uses and which tracks play each sound; duplicate or rename it.

### SD card: fix

- **[Clean Up](docs/clean-up.md)**: deletes `.DS_Store`, `._*`, `Thumbs.db` and Ableton `.asd` files.
- **[Convert to 48 kHz](docs/convert-48k.md)**: resamples the WAV files nothing uses, through checked copies.
- **[Relink Missing Files](docs/relink.md)** (experimental): points projects at samples that were moved.

### SD card: backup and sharing

- **[Backup](docs/backup.md)**: mirrors the whole card into a folder on disk, copying only what changed.
- **[Share Projects](docs/share-projects.md)** (experimental): a zip of a few projects and the files they use, to copy
  onto someone else's card.

## Firmware

Tested with Tonverk firmware 1.5.0 and earlier. The Tonverk's file formats (projects, presets) are not documented by
Elektron: Tontools reads them from what the device writes, and says so when it meets a format it does not know.
**Back up your SD card before changing anything on it.**

## Feedback

Found a bug or have an idea? [Open an issue](https://github.com/tomcodes/tontools/issues/new/choose). Questions and
discussion: the [Tontools thread on Elektronauts](https://www.elektronauts.com/t/tontools-an-executable-with-useful-tools-for-the-tonverk/257541).

## Building from source

Rust, Node.js and pnpm are needed, plus the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```
pnpm install
pnpm tauri dev      # run the app
pnpm tauri build    # native installers in src-tauri/target/release/bundle/
cd src-tauri && cargo test
```

Built with Rust, Tauri 2 and Vue 3, written with [Claude](https://claude.com/claude-code).

## License

Copyright © 2026 Phonosheet. Tontools is free software, under the [GNU General Public License v3.0 or later](LICENSE):
you may use, study, change and share it, and any version you pass on must stay free under the same license.

## Disclaimer

Unofficial project, not affiliated with or endorsed by Elektron. Tonverk is a trademark of Elektron Music Machines
MAV AB.
