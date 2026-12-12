# Edit

Opens a multi-sample (`.elmulti`) and lets you change it: loops, velocity layer thresholds, key centers, its name.
Nothing is written until you save. Normalize and a lighter copy are actions of Edit too.

![Edit](images/edit.png)

The **Multi-samples** panel on the left lists every multi-sample of your SD card (everything under `User/`), with a
filter; click one to open it. **Choose folder…** lists the multi-samples of another folder instead (remembered for next
time), and the card button goes back to the card. To open one file anywhere else, use **Open a .elmulti file…** or drop
it anywhere on the window. Opening another multi-sample with changes not saved asks first.
The bar at the top shows the multi-sample's name (click it to rename it), whether it has changes not saved yet, undo /
redo (Ctrl+Z, Ctrl+Shift+Z) and **Save as…**, then the actions on the whole multi-sample.

## Sample Slots

A grid of every sample slot: key zones across, velocity up. Each row is named by the velocities that play it
("95-126", "127"); the softest row also takes the velocities under its threshold. Colours show the loop state and what
Find Loop found; a pencil marks a loop you changed by hand. While a big multi-sample opens, the slots still loading
pulse.

Click a cell to show its sample. Keys: ← → key zones, ↑ ↓ velocity layers (each slot reached plays its loop point),
Space plays / stops, Esc stops.

## Play

The keyboard (computer or MIDI) plays the multi-sample **as it is on screen**, loops and thresholds included, saved or
not. Edit opens on the layer that velocity 100 plays, and the keyboard plays at 100; pick another row and it plays in
that row's range.

- **Follow the keyboard**: each note you play shows its sample slot.
- **Edited / Original** (Tab): hear the file as it was opened, to compare.
- **Amp envelope**: for listening only (the multi-sample holds no envelope, the Tonverk's AMP page does).
- **Key Map**: which key zone each key plays, and how far it is transposed.

## Loops

The waveform shows the loop: drag **S** (loop start), **E** (loop end) and **X** (crossfade), or the loop itself by its
middle. Points snap to the nearest zero crossing (hold Alt for an exact position). Ctrl + wheel zooms, the wheel
scrolls; "Whole sample" and "Around the loop" set the view. Under it, the join as it is heard.

- **Hear the loop**: a note held 4 seconds.
- **Loop point**: just the join, over and over, played again as you move the points.
- **Find Loop**: finds a loop in the held part of the sound, where it matches best. **Match the timbre** also
  compares the brightness on both sides (for sounds that evolve), and uses a long crossfade when they still differ.
  **Shortest loop** sets the minimum length. A sound with no held part (drum, piano) gets no loop.
- **Find loops…** (top bar): the same for every slot, with the same settings. Slots that already loop are kept unless
  you ask. How many good, fair and poor loops were found shows under the bar; the grid colours show which.
- **Copy this loop** to the other layers of the note, or to every slot: each point moved onto that sample's nearest
  zero crossing, the match scored again.

## Velocity layers

The bar under the sample moves the thresholds: drag a handle to change the velocity a layer starts at. By default the
change applies to every key zone with the same number of layers.

Some `.elmulti` files list their layers loudest first: Edit reads them by velocity whatever the order, and keeps the
file's order when saving.

## Check tuning and levels

Measures the pitch each key zone really plays at, and its level. The cents off appear under the grid; "?" when the
pitch is not clear. Nothing changes until you choose "Set the key center to …" for a zone, or for every zone measured
surely and 5 cents off or more (a sound detuned on purpose stays as it is). Levels appear as bars; a zone 3 dB or more
away from its neighbours is pointed out. The outcome, and the button that sets every key center off, are under the grid.

## Normalize

Brings the multi-sample's loudest peak to a target (−0.3 dBFS by default) without changing how loud its notes are
relative to each other.

- **Per velocity layer**: the loudest note of each layer reaches the target; the notes of a layer keep their levels,
  soft layers come up to the loud ones.
- **Whole multi-sample**: one gain for everything, every level difference kept.

Write a **new multi-sample** ("<name> NORM", the original untouched) or **replace the samples** (projects that loaded
this multi-sample play the same files and will sound different too). The dialog warns about peaks above 0 dBFS (a
float render keeps them, the Tonverk would likely clip them), samples shared by several layers, and large gains that
bring up the background noise. Edit then opens the result.

## Lighter copy

A new multi-sample with fewer key zones and velocity layers, without rendering again: the samples kept are copied with
their loops and trims. Pick one of the detail levels (XLite to XHigh) or your own numbers; the grid shows what is kept.
The original is never touched, and Edit opens the copy.

## Saving

**Save as…** writes either a new `.elmulti` next to the one opened (it shares the same samples) or overwrites the one
opened, after a confirmation.
