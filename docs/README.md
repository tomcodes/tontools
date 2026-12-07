# Tontools documentation

Tontools is a free desktop toolbox for the Elektron Tonverk. Start with [Getting started](getting-started.md), then
open the page of the tool you need.

## Multi-samples

From a VST in your DAW to a multi-sampled instrument on the card, then shaping it.

- [New Multi-sample](new-multi-sample.md): plan the notes, render them in your DAW, slice the render into a multi-sample.
- [Edit](edit.md): loops, velocity layers, tuning and levels, Normalize, a lighter copy.
- [Preview](preview.md): hear a multi-sample through ready-made note sequences, export the result.

## Drum kits

- [Kit Generator](kit-generator.md): draw drum kits at random from your one-shots, play them, save one as a drum set.

## SD card

Inspect (read only):

- [Health Check](health-check.md): what is missing, broken or unused on the card.
- [Samples](samples.md): browse and play every sample and preset on the card.
- [Storage Report](storage-report.md): what takes up space.
- [Projects](projects.md): what a project uses, where each sound plays.

Fix (writes to the card, back it up first):

- [Clean Up](clean-up.md): delete the files computers leave behind.
- [Convert to 48 kHz](convert-48k.md): resample the WAV files nothing uses.
- [Relink Missing Files](relink.md): point projects at samples that were moved.

Backup and sharing:

- [Backup](backup.md): mirror the whole card into a folder on disk.
- [Share Projects](share-projects.md): a zip of a few projects and the files they use, for someone else's card.

## Words used

Tontools uses the Tonverk's own vocabulary:

- **Multi-sample**: an instrument made of many samples, described by a `.elmulti` file next to its WAV files.
- **Key zone**: a range of keys played by one recorded note; its **key center** is the note it was recorded at.
- **Velocity layer**: the samples of a key zone played from a given velocity up to the next layer's.
- **Sample slot**: one sample of a velocity layer, with its loop and trim points.
- **Loop mode / loop start / loop end / loop crossfade**: how a sample keeps sounding while a note is held.
- **Trim start / trim end**: the part of the file that plays.
