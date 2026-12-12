# New Multi-sample

Turns a VST (or any instrument in your DAW) into a multi-sample on the Tonverk's card. Tontools plans the notes and
writes a MIDI file; your DAW plays it through the instrument and renders one long audio file; Tontools cuts that file
into one sample per note and velocity, and writes the multi-sample.

![New Multi-sample, Settings step](images/new-multi-sample.png)

One screen, three steps.

## 1. Settings

- **Name** of the multi-sample.
- **Key range**: the lowest and highest keys, typed by name (`C1`, `F#5`) or number, or set on the keyboard. The dots
  on the keyboard are the keys that will be recorded; the keys you hold on your MIDI keyboard light up, to find the
  range of your instrument.
- **Step**: one key recorded every N semitones. The Tonverk plays the keys in between by transposing the nearest one.
- **Velocity layers**: how many velocities each key is recorded at, between a minimum and a maximum. The **Drive**
  bends the curve as in Ableton Live's Velocity device: positive packs the layers near the top, negative near the
  bottom, 0 spaces them evenly. The chart shows each recorded velocity (dots) and the velocities played on the Tonverk
  that pick it (bars); drag the first or last dot to set the minimum or maximum, anywhere else to bend the curve.
- **Timing**: drawn as one note. **Pre-roll** (silence before the first note), **note** length, **release** (the
  sound fading after the note off), **guard** (silence before the next note). Drag the edges or type the values.
- **BPM**: only has to match your DAW's tempo.

Six built-in detail levels (XLite to XHigh) give ready-made settings; save your own as presets. The defaults (keys
21 to 108, a step of 3, 16 layers, 10 s notes) give 480 samples and a render of about 96 minutes.

The figures under the settings estimate the render's length and size, and the multi-sample's size on the card.

"Save and render in your DAW" keeps the job: it stays listed under **In progress** on the left, even after Tontools
is closed.

## 2. Render in your DAW

1. Set your DAW's tempo to the plan's BPM.
2. Drag the MIDI file from Tontools onto a MIDI track that plays your instrument ("Show the file instead" if dragging
   does not work).
3. Render (export) that track from the start to the end of the MIDI clip, as a **48 kHz** WAV file. The MIDI file
   ends with a very short last note so that the clip covers the whole render: export the whole clip.

Pick your DAW's **export folder** once: Tontools watches it while a job waits for its render and opens the new WAV
file by itself when it is finished.

## 3. Slice

Drop the rendered WAV (or let Tontools pick it up from the export folder). The WAV that will be sliced is shown in a
box that says where it comes from (**Found in your export folder**, outlined, or **Chosen by you**), then its name, when
it was written ("2 min ago"), how long it lasts next to how long the render should last (a tick when it is long
enough), its format and folder; **Show the file** opens its folder, **Use another file…** replaces it.

Under it, **Other WAV files in the export folder** lists the folder's other WAVs, newest first, each with why it was not
taken: a newer render fits too, written before this multi-sample was saved, too short, still being written, not at
48 kHz. Click one to slice it instead.

The WAV is cut at each note: silence trimmed
before the attack, the tail kept until it fades out, a short fade-out added. Each sample is checked: **ok**,
**silence** (nothing recorded: check the instrument and the track), **clipped** (peak at full scale: lower the level
and render again). Click a cell to hear its sample.

The multi-sample is written to `User/Multi-sampled Instruments/<Name>/` on the card: one WAV per key and velocity
(`<Name>_C4_v127.wav`) and the `<Name>.elmulti` the Tonverk loads.

**Normalize the samples**: tick it to bring the multi-sample to a target level right after slicing, as set in
[Edit's Normalize](edit.md#normalize).

Only 48 kHz renders are accepted: the Tonverk works at 48 kHz.

## History

Sliced jobs move to the **History**. Open one to see how it went, then:

- **Reuse these settings**: a new multi-sample with the same settings.
- **Render again**: the same MIDI file, for a new render.
- **Open in Edit**: when its `.elmulti` is still on the card.
