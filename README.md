# Tontools

A free desktop toolbox for the **Elektron Tonverk**, for Windows and macOS. It builds multi-sampled instruments from
a VST rendered in Ableton Live, and looks after the Tonverk's SD card: health check, sample browser, storage
report, projects, clean up, 48 kHz conversion and backup.

Everything runs locally: no data leaves your computer, and the card is only written to when you ask.

**[Download the latest version](https://github.com/tomcodes/tontools/releases/latest)**: `.exe` or `.msi` for Windows,
`.dmg` for macOS (Apple Silicon and Intel).

## Tools

### Multi-samples

- **Generate**: builds the MIDI file and the plan that drive a VST render in Ableton Live (key range, step, velocity
  layers, note length, release), from six built-in detail levels or your own settings.
- **Slice**: cuts the rendered WAV into one sample per key zone and velocity layer, and writes the `.elmulti`.
- **Edit**: renames a multi-sample, moves its velocity layer thresholds, sets loop points per sample slot.
- **Preview**: plays a multi-sample through ready-made note sequences (keys, bass, pads, chromatic, velocity ramp)
  and exports the result as WAV.
- **Thin Out**: derives a lighter multi-sample from a heavy one, with fewer key zones and velocity layers, without
  rendering again.

### SD card: inspect (read only)

- **Health Check**: samples and wavetables missing from projects, multi-samples and presets, unreadable files,
  files not at 48 kHz, computer junk, and the audio files nothing on the card uses. Each finding links to the tool
  that fixes it.
- **Samples**: browse and play every sample on the card, yours and the factory library's, like Ableton Live's browser:
  keyboard navigation, instant playback, coloured waveform, loop detection, search. Presets play from the computer
  keyboard or a MIDI keyboard, with their full setup shown.
- **Storage Report**: a treemap of what takes up space on the card, per folder and file type.
- **Projects**: what each project uses (samples, wavetables, multi-samples), with files missing from the card
  flagged; duplicate or rename a project.

### SD card: fix

- **Clean Up**: deletes `.DS_Store`, `._*`, `Thumbs.db` and Ableton `.asd` files.
- **Convert to 48 kHz**: resamples, in place, the WAV files nothing on the card uses, through a checked copy, keeping
  their metadata. Projects, presets and multi-samples are never changed.

### SD card: backup

- **Backup**: mirrors the whole card into one folder on disk, copying only what changed.

## Installing on macOS

The app is not signed by Apple, so macOS blocks it the first time:

1. Open the `.dmg` and drag Tontools to Applications.
2. Open it once: macOS refuses.
3. macOS 15 and later: System Settings > Privacy & Security, scroll down, "Open Anyway". macOS 14 and earlier:
   right-click the app in Applications > Open > Open.
4. If macOS says the app "is damaged", run this in Terminal, then open it again:
   `xattr -cr /Applications/Tontools.app`

The first time Tontools reads the SD card, macOS asks whether it may access removable volumes: allow it.

## Firmware

Tested with Tonverk firmware 1.5.0 and earlier. The Tonverk's file formats (projects, presets) are not documented
by Elektron: Tontools reads them from what the device writes, and says so when it meets a format it does not know.
Back up your SD card before changing anything on it.

## Building from source

Rust, Node.js and pnpm are needed, plus the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```
pnpm install
pnpm tauri dev      # run the app
pnpm tauri build    # native installers in src-tauri/target/release/bundle/
cd src-tauri && cargo test
```

Built with Rust, Tauri 2 and Vue 3, written with [Claude](https://claude.com/claude-code).

## Disclaimer

Unofficial project, not affiliated with or endorsed by Elektron. Tonverk is a trademark of Elektron Music Machines
MAV AB.
