# Getting started

## Install

Download the installer for your system from the [latest release](https://github.com/tomcodes/tontools/releases/latest).

**Windows**: run the `.exe` (or the `.msi`). Windows SmartScreen may warn that the publisher is unknown: "More info" >
"Run anyway".

**macOS** (Apple Silicon and Intel, one universal `.dmg`): the app is not signed by Apple, so macOS blocks it the first
time.

1. Open the `.dmg` and drag Tontools to Applications.
2. Open it once: macOS refuses.
3. macOS 15 and later: System Settings > Privacy & Security, scroll down, "Open Anyway". macOS 14 and earlier:
   right-click the app in Applications > Open > Open.
4. If macOS says the app "is damaged", run this in Terminal, then open it again: `xattr -cr /Applications/Tontools.app`

The first time Tontools reads the SD card, macOS asks whether it may access removable volumes: allow it.

**Linux**: an `.AppImage` (make it executable, `chmod +x Tontools*.AppImage`, then run it), or a `.deb` / `.rpm`
package for your distribution.

## Home

Tontools opens on **Home**: the tools in two parts, **Create** (multi-samples, drum kits) and **SD Card** (inspect,
fix, backup). Hover a tool to read what it does. The top bar shows where you are; click **Tontools** to come back.

![Home](images/home.png)

- Tools marked **Experimental** work but have not been fully checked on the Tonverk yet: their screen says so.
- Tools marked **Writes to the card** change files on it. They are dimmed while the card is write-protected.

## The SD card

Take the card out of the Tonverk and put it in your computer. Tontools finds it by itself (a card is a volume with
`Elektron` and `User` folders at its root) and shows it in the top bar. With several cards, or a copy of a card in a
folder on disk, pick it there ("Locate card…"). The card is remembered for the next launch.

Every SD card tool works on that card. Tontools reads it once in the background (a bar under the top bar shows it),
then follows its changes: a file copied by another program, or the card taken out and put back, are picked up without
a refresh.

**Back up your card** ([Backup](backup.md)) before using a tool that writes to it.

## Playing sounds

Several tools play instruments live (Samples, Kit Generator, Edit):

- **Computer keyboard**, as in Ableton Live: the middle row of letters plays the white keys, the row above the black
  keys, two keys move the octave down and up. The labels follow your keyboard layout (AZERTY, QWERTY, QWERTZ).
- **MIDI keyboard**: pick it in the top bar. Any channel, real velocity, and the sustain pedal holds the notes you let
  go of until you lift it. **Velocity to volume** in the same menu sets how hard you play changes the volume, even with
  a single velocity layer, as the Tonverk's VELOCITY TO VOL: Off, Log, Lin (the default) or Exp. It is reconnected by itself when plugged back in.

The volume slider in the top bar sets the level of everything Tontools plays. The sun / moon button switches between
light and dark themes.

## Firmware

Tested with Tonverk firmware 1.5.0 and earlier. The Tonverk's file formats (projects, presets) are not documented by
Elektron: Tontools reads them from what the device writes, and says so when it meets a format it does not know.
