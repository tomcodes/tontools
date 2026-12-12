# Tontools

Desktop app (Rust + Tauri 2 + Vue 3 / TypeScript / Vite / Pinia) that builds multi-sample
instruments for the Elektron Tonverk from a VST rendered in Ableton Live.
No Python. All audio and file processing is Rust (`src-tauri/`); Vue (`src/`) is UI only.

**Language: everything is in English** (UI text, error messages, comments, docs), using the Tonverk's
own vocabulary: multi-sample, key zone, key center, velocity layer, sample slot, loop mode / loop start /
loop end / loop crossfade / keep looping on release, trim start / trim end.
The render comes from any DAW: UI text and docs say "your DAW", not Ableton Live (Live is named only for its own
files, `.asd`, and for comparisons such as "like Ableton Live's browser").

## Commands

```
pnpm install        # once (pnpm only, never npm)
pnpm tauri dev      # dev app (Vite on :1420)
pnpm typecheck      # vue-tsc
cd src-tauri && cargo test
pnpm tauri build    # native binary + packages in src-tauri/target/release/bundle/
```

The dev build optimises the libraries (`[profile.dev.package."*"] opt-level = 3` in `Cargo.toml`): unoptimised,
symphonia decoded a 480-sample piano in ~50 s instead of ~10 s (release: ~2 s).

## User documentation

`README.md` (overview, download, one line per tool) and `docs/` (one page per tool, `docs/README.md` the index,
`docs/getting-started.md` install and basics), shown by GitHub. Written for users, in the Tonverk's vocabulary,
without the implementation. When a tool changes in a way a user would notice, update its page in the same change.

## Home and the tool registry

The app opens on a **Home** screen in two parts on the same three columns: **Create** (Multi-samples, its tools in
workflow order, and Drum kits) and **SD Card** (Inspect, Fix, Backup); a column = a group, its title and `hint` on one
line. Each entry shows
its icon, title and `short` (a few words); the full `description` appears in a bubble after a short hover. `planned` entries are the
roadmap: kept in the registry but hidden from Home (`SHOW_PLANNED = false` in `HomeView.vue` shows them greyed
out as "Coming soon"). `experimental` entries are built but not fully tested yet (not checked on the device): Home shows them to everyone
with an "Experimental" badge, and `App.vue` opens their screen with a warning banner (plus "back the card up first"
when the tool `writes`). Home is built from `src/tools.ts` (`TOOLS`): to add a feature, add an entry there and a view branch in
`App.vue`. There are no tool tabs: the top bar shows "Tontools / <group> / <tool>" and the brand goes back to Home.
Groups (`TOOL_GROUPS`, each with a one-line `hint` under its title): **Multi-samples** (New Multi-sample → Edit /
Preview, `step` = position in that workflow; Normalize and Thin Out are dialogs of Edit), **Drum kits** (Kit Generator), **SD Card · Inspect** (read only: Health Check, Samples, Storage Report, Projects),
**SD Card · Fix** (write to the card: Clean Up, Convert to 48 kHz, Rename & Relink), **SD Card · Backup** (Backup,
Share Projects, Restore). A tool that changes the card has `writes: true`: Home badges it "Writes to the card" and dims it with
"Card is write-protected" while `card.readOnly`. The Health Check is a diagnosis only: its findings link to the tool
that fixes them (junk / `.asd` → Clean Up, not 48 kHz → Convert to 48 kHz) through `src/nav.ts` (`screen`,
`openTool`, `goHome`, shared with `App.vue`). The check runs by itself (see 7.), and Home badges the Health Check
entry with its outcome ("N errors", "N warnings", "All good", "Checking…" before the first one).
On the right of the top bar, `components/CardPicker.vue` shows the current SD card (see "The SD card" below), then
`components/MidiPicker.vue`, the MIDI input (`midi_in.rs`, crate `midir`, `stores/midi.ts`: one device at a time, its
full name kept in localStorage and matched without ALSA's client:port numbers, reopened by itself when plugged back
in, polled every 3 s while missing; ALSA's "Midi Through" hidden; an activity light flashes on every note): its notes
play the preset armed in Samples (any channel, real velocity, CC 64 = sustain pedal (down from 64: a key released goes on held, looping, until the pedal
comes up; the pedal state kept in `LiveState` for an output opened later), CC 120 / 123 = all off, sustained notes too; **Velocity to volume** in its menu, `live::VelocityCurve` as the
Tonverk's VELOCITY TO VOL: `off` / `log` / `lin` (default) / `exp` = amplitude 1 / v^0.5 / v / v², v = velocity / 127, the
device's curves being undocumented; `set_velocity_curve`, kept in `LiveState`, localStorage `tontools.velocityToVolume`;
MIDI notes only: their `LiveEvent::NoteOn` carries the `gain`, the computer keyboard's `None` keeps `sampler::velocity_gain`; sent from the MIDI thread
straight to `LiveState`, and emitted as `midi-note` to light the on-screen keys), then
`components/VolumeControl.vue`, the master volume of the whole app (`src/volume.ts`: slider 0..100 and mute kept in
localStorage, gain = (level / 100)², sent by `set_master_volume`; the `Player` applies it inside every source with
~20 ms smoothing, so it acts at once on what plays, fades included), then the theme toggle; an "About" button opens `components/AboutDialog.vue` (version from the Tauri app API, author link,
disclaimer). External links go through `tauri-plugin-opener` (`opener:default` capability).

## The SD card

One card for the whole app, held by `stores/card.ts` (`root`, `label`, detected `cards`): picked in the top bar
(detected cards, "Locate card…", "Forget"), remembered in `<app config dir>/card.json` (`load_card` / `save_card`,
re-validated at launch; before `card.json` exists the `source` older versions saved in `backup.json` is used). At
launch the saved card is restored, else the only card plugged in is taken. A copy of the card on disk (same layout)
is accepted like the card itself. Every card tool reads it instead of choosing its own: Backup (source), Health
Check, Project Inspector, and by default Storage Report (card root) and Preview (`User/Multi-sampled Instruments`);
those two follow the card until another folder is chosen by hand (`followsCard`). Without a card the card tools
show `components/NoCard.vue` (Refresh / Locate card…). The SD card icon is `components/SdCardIcon.vue` (Lucide has
none), drawn in the Lucide style.

## The three screens

0. **New Multi-sample** (`MultisampleView`, `stores/multisample.ts` over `generate.ts` (settings, presets) and
   `slice.ts` (slicing), `jobs.rs`) — one screen in three steps: **Settings** (name + the plan parameters below),
   **Render in your DAW** (checklist with this plan's BPM and length; the MIDI file is dragged out of Tontools into the DAW by
   `components/DragFile.vue`, `tauri-plugin-drag` (`drag:default`), drag image drawn on a canvas from the theme
   tokens, "Show the file instead" via the opener's `revealItemInDir`; the DAW's **export folder**, picked once
   (`components/ExportFolder.vue`, localStorage `tontools.exportDir`), is looked at every 2 s while the open job waits
   for its render (Render or Slice step, no WAV loaded): `list_renders(dir, since, min_secs)` (`render_watch::candidates`)
   lists the folder's WAVs (not its sub-folders), newest first, 30 at most, each with a `Verdict`: `render` = the newest
   written after the job was made or last sliced, unchanged for 3 s, readable and lasting at least the last note-off
   (any rate: Slice says why it refuses one), else `older_render`, `before_job` (header not read), `writing`,
   `too_short`, `unreadable`; the render is opened in Slice at once, never twice unchanged (`pickedUp`); the list is read
   again on reaching Slice (`renders` in the store). Slice shows the WAV loaded as a card: "Found in your export folder"
   (outlined in accent) or "Chosen by you", file name, "Written 2 min ago (at 14:32)", its length next to the plan's
   `total_secs` (a tick when it reaches the last note-off), format, folder, Show the file, Use another file…
   (`DropZone` `compact`); under it a folded "Other WAV files in the export folder (N)", each with when, how long and its
   verdict in words (and the rate when not 48 kHz), a click loads it), **Slice** (drop the WAV, or the one picked up from the export folder; output into
   `<card>/User/Multi-sampled Instruments/<Name>/` unless the card is missing / read-only or a folder was picked;
   `start_slice` refuses an existing output folder; a "Normalize the samples" checkbox, localStorage
   `tontools.sliceNormalize`, off by default, passes Normalize's mode and target as `normalize` and the new samples are
   normalized in place once sliced, `slice-normalize-progress` meanwhile, the result in `SliceSummary.normalize_gain_db`
   or `normalize_error`). The user never handles the MIDI or the plan: "Save and render in your DAW" (under the name; Enter in the field does the same) calls
   `create_job(params, name)`, which writes `<Name>.mid` (sanitized), `plan.json` and `job.json` `{ name, created, sliced }`
   into `<app data dir>/multi-samples/<id>/` (through `<id>.tontools-part`); `list_jobs` (newest first) feeds the
   "In progress" and "History" lists on the left, `delete_job(id)`; the open job id is kept in localStorage and reopened
   on its Render step. Once sliced, `mark_job_sliced(id, summary)` records `Sliced { at, elmulti_path, ok, silence,
   clipped, errors }` and the job moves to the history. Opening a
   history entry shows its summary (outcome, settings, `elmulti_exists`): "Reuse these settings" (Settings with its
   params, name empty), "Render again" (its Render step, same MIDI), "Open in Edit" when the `.elmulti` is still there.
   A job in progress goes back to Settings from the step bar (`editSettings`: its params and name, `editing` set);
   saving creates a new job and deletes the old one, Render / Slice reopen it unchanged. The figures: render length,
   WAV size (`size_gb`, the whole render), and the multi-sample's size at most (every slot's slicing window,
   `0.05 + note + release + 0.3` s, before the silences are trimmed), both shown as estimates.
   Key range: `components/NoteInput.vue` (a note typed by name or number, `parseNote` in `format.ts`, shown by name,
   ↑ / ↓ = a semitone) and `components/KeyRangePiano.vue` (SVG piano C0…C8, wider if the range goes past; range
   highlighted, sampled keys dotted from the plan's `pitches`, keys held on the MIDI keyboard lit in `--accent` from `midi.notes`; click / drag moves the nearer end; keys drawn with the
   `--key-white` / `--key-black` tokens, the same in both themes).
   Velocity layers: `components/VelocityChart.vue`, a small SVG in the Velocity Layers panel in the manner of Live's
   Velocity device (across: "velocity layers, softest → loudest"; up: "velocity 1–127"; a legend names dots and bars): the curve, each layer's velocity recorded in the DAW (dots) and the band
   of velocities played on the Tonverk that pick it (threshold to next threshold, as Slice writes them); hovering a
   column names both. Dragging the first / last dot sets min / max, anywhere else bends the curve (drive, the curve
   made to pass through the pointer), double-click = drive 0; the chart computes the velocities as `plan.rs` does, so
   it follows the pointer before the plan comes back. Next to it: Min / Max fields, a Drive slider and field.
   Timing: `components/TimingChart.vue`, one note drawn as an envelope (pre-roll, note held, release falling, guard,
   the next note starting), each segment named with its duration, widths proportional with a 40 px minimum, above it
   the length of a note × the note count = the render; dragging an edge sets the duration before it (at that
   segment's seconds per pixel when the drag starts); the number fields stay below. The BPM only has to match Live.
   The sections 1 and 2 below describe the plan and the slicing it relies on.
1. **Plan** (`plan.rs`, `midi.rs`) — a `<Name>.mid` + `plan.json`.
   Params: low/high key (MIDI 0-127), step in semitones, velocity layers, drive (-100..100, as Live's Velocity
   device: layer at position t in 0..1 recorded at `min + (max - min) × t^(2^(-drive / 50))`, 0 = evenly spaced,
   50 = the square root older versions called `tight_high`, negative = denser near the bottom; repeated velocities
   merged), velocity min/max, note length,
   release, guard, pre-roll (s), BPM. Defaults: 21-108, step 3, 16 layers, linear 8→127,
   note 10 s, release 1.5 s, guard 0.5 s, pre-roll 1 s, 120 BPM → **480 slots, 96.2 min**.
   Timeline: `slot_len = note + release + guard`, `start_i = pre_roll + i × slot_len`,
   `total = pre_roll + n × slot_len + (note + release)` (final tail margin).
   Slot order: ascending pitch, then ascending velocity. One MIDI marker (meta Marker) per key.
   MIDI: format 0, PPQ 480, tempo = plan BPM. **The Live set must run at the same BPM.**
   Live ignores the MIDI end-of-track and sizes the clip to the last note-off rounded up to the bar, so the
   file ends with an **end note** (`midi::end_note`: G9 = 127, velocity 1, a sixteenth, its note-off at
   `total_secs`, its note-on after the last slot's slicing window, both pushed later when there is no room):
   the clip then reaches `total_secs` and the user exports the whole clip; Slice never sees that note. Not
   yet checked in Live. Slice errors when the render ends before the last note-off, and warns when it ends
   before the last release.
   Size estimate: stereo 48 kHz 24-bit, GB = 1e9 bytes.
   Files written before the drive (`curve`: `linear` / `tight_high`) are read through `PlanParamsFile` (0 / 50).
   Presets: six built-in detail levels XLite → XHigh (compiled in `presets.rs`, read-only) + user presets in `<app config dir>/presets.json`
   (`{ presets: [{ name, params }] }`). The last params used are saved to `last_params.json` in the same
   folder (debounced) and restored at startup. Saving under a built-in name is refused.
2. **Slice** — the rendered WAV (one track exported from the start to the end of the MIDI clip,
   **48 kHz required**, anything else is refused with a message) + the job's plan + a multi-sample name.
   Per slot: window `[start − 0.05, start + note + release + 0.3]` (bounded by the next slot's start),
   attack = first sample > −60 dBFS keeping 5 ms before, end = last sample > −84 dBFS + 50 ms,
   30 ms linear fade-out. Output WAV 24-bit, source channels/rate. Clipped = peak ≥ 0.999.
   Slicing runs in a thread (`start_slice`) and emits `slice-progress` (SlotResult) then `slice-done`.
   Statuses: `ok`, `silence`, `clipped`, `error`. Clicking a cell auditions the sample (rodio, dedicated audio thread).
   Output: `<Name>/<Name>_<NoteName>_v<vel:03>.wav` + `<Name>/<Name>.elmulti`. The name is made safe for exFAT and Windows (`slice::sanitize_name`, `safeFileName` in `format.ts`): spaces kept as in Elektron's own library, `/ \ : * ? " < > |` and control characters dropped, trailing dots removed.
3. **Edit** — opens a `.elmulti`; once open, an **action bar** at the top shows its name (renamed in place: an input
looking like a title) and size, "changes not saved yet", undo / redo and Save as…, then the actions on the whole
multi-sample, each with an ⓘ: **Find loops…** (`components/FindLoopsDialog.vue`: Match the timbre, Shortest loop, keep or
replace the loops already set; its progress and outcome good / fair / poor shown in a line under the bar, until closed),
Check tuning and levels (its outcome and "Set their key centers…" in the Sample Slots panel, under the cents and level
rows), **Normalize…** (3e), **Lighter copy…** (3c). The left column: Multi-samples (`stores/editLibrary.ts`: every `.elmulti` under the card's
`User/` through `list_elmultis` (the card's index and read cache), or under a folder chosen by hand, kept in localStorage
`tontools.editFolder`, the card button going back; listed again on `index-changed`; a filter (every word, name and
folders); each row = name, the folders between the root and its own folder (`Multi-sampled Instruments` and a folder
named after it left out), its key zone count; then "Open a .elmulti file…", `DropZone`'s `compact`, a file dropped
anywhere still opens; opening another one with changes not saved asks first), Play, Amp Envelope. **undo / redo** (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y, buttons next to Save as…: JSON
   snapshots of the multi-sample once it has been still 400 ms, 200 at most; Find loops for every slot and a copied loop
   are one step (`batch`); undoing writes the snapshot back into the same objects, so the selection, marks and results
   keep their slots), **Check tuning and levels** (`measure_tuning(path, trims, key_center)` and `measure_level(path, trims)`, `tuning.rs`: each key zone's loudest
   layer, first slot; windows over 10-70 % of the slot, YIN's normalised difference searched within half an octave of the
   key center, the deepest dip if under 0.6, the median period; clarity = share of the 9 windows within 15 cents of it,
   under 0.5 = no clear pitch; cents shown under the grid, "?" under 0.75, derived from the pitch measured and the key
   center as it is now; nothing changes until "Set the key center to …" (one zone) or "Set their key centers…" (every
   zone measured surely and 5 cents off or more): a sound detuned on purpose stays; decimal key centers are in the format,
   not yet checked on the device; level = RMS of the 50 ms windows within 20 dB of the loudest, a bar row under the grid
   scaled from 6 dB under the softest zone, a zone 3 dB or more off the median of the two zones each side pointed out),
   **Compare** (the keyboard plays "Edited" or "Original", the file as it was opened, `comparing` / `baseline` in the
   store, Tab switches), **Key Map** (`components/KeyMap.vue`: each key's key zone, nearest by pitch, a tie to the
   lower, as the sampler maps it, and its transposition note − key center as a bar up / down, 7 semitones or more in
   `--warn`; a click shows that zone), **Played** in turn / at random (a layer's `strategy`, shown when it holds several sample
   slots: every factory multi-sample uses `Forward`, 118 of their layers hold 3 to 8 takes; `Random` reported to work by
   users, undocumented; Tontools plays the first slot), renames it, moves velocity layer thresholds (0-127 bar, one handle per layer,
   applied by default to every key zone with the same layer count), edits loop points per sample slot,
   saves through `components/SaveElmultiDialog.vue`: either a new `.elmulti` next to the one opened (`save_elmulti_as`,
   "<name> LOOP" by default, its `name` = the file name, refused when taken case-insensitively; samples shared, the editor
   goes on with the new file) or the one opened overwritten (`save_elmulti`, after a second modal, Cancel focused); both through `elmulti::write_safely`
   (`.tontools-part` then rename) after `require_writable`. One sample slot is shown at a time, picked in a grid (key zones across, velocity layers up, coloured by
   loop state and Find Loop's verdict, a pencil on the slots whose loop was changed by hand since the file was opened,
   `store.manual` by slot (raw object, not file: one file may sit in many slots; Find Loop results too), set by `markManual` from the fields and handles, cleared by Find Loop;
   rows named by the velocities that play them, under a "velocity" heading ("95-126", "127", the softest from 1
   since it also takes what is under its threshold; "*" when the key zones differ, the selected zone's shown, each cell's
   own in its tooltip; the shown slot titled "C3 · velocity 95-126"),
   the shown cell outlined in accent with its row and column names bold, the cells sounding framed with a dot
   (`store.sounding`, from the playheads, faded over the release); `store.select(zone, layer, slot)`): `components/SampleEditor.vue` holds
   `components/LoopWaveform.vue`, the waveform (`slot_peaks(path, from, to, points)`, min / max per column, one
   column per frame when zoomed in) with the loop drawn on it (region, S / E handles, the crossfade as a ramp ending
   at the loop end and the frames before the loop start it blends in, trims shaded); S, E and the crossfade handle X
   are dragged, the region by its middle; on release S and E land on the nearest rising zero crossing within 3 ms
   (`snap_loop_point`; Alt = exact). "Whole sample" (the slot between its trims: one file may hold every note, each slot a stretch of it; times shown from the trim start) / "Around the loop" (localStorage `tontools.editLoopZoom`); Ctrl + wheel (or a pinch) zooms around the pointer, the wheel scrolls, dragging the background moves, + / − zoom around the middle, a scroll bar under it shows and moves the view (`free`: a view set by hand, kept until a view button or another slot; at least 100 frames, never past the trims; the waveform fetched 40 ms later is drawn where its frames are, so it never drifts from the handles); the
   view follows the loop except during a drag. Under it, the loop point as heard: 400 frames each side, the loop end
   with the crossfade applied as `SlotPlayer` plays it, then the loop start. Decoded slots stay in the managed
   `slot_audio::EditCache` (emptied when another folder opens). **Play**: `components/LiveKeyboard.vue` (computer
   keyboard as in Samples, octave keys, clickable, MIDI notes lit; dots on the key zones, the shown zone outlined,
   the first key always C3 when Edit opens, moved only by the octave keys / buttons; the slot shown on opening = key zone 0's layer that velocity 100 plays; velocity = 100 when the shown layer takes it, else the middle of its range) plays the multi-sample as it
   is on screen: `arm_elmulti(dir, multi)` on opening (the decoding reported as `edit-arm-progress` { done, total, pending } about every 100 ms, `total` = every file
   the multi-sample plays, those already decoded, such as the slot shown, counted as done from the start, `pending` = the `sample` names still to decode, shown as a "Loading the samples" bar above the grid and as dashed, pulsing cells in it, "loading" in the legend) and at most every 60 ms while it changes (the instrument
   swapped on the live output, no gap; a voice still on the same decoded sample takes the new loop and trims at
   once, `SlotPlayer::retarget`, brought back into the loop when past its end), `disarm_live` on leaving. Playheads: the live source publishes every voice
   (`live::Playhead { id, note, velocity, zone, layer, slot, frame, held, level }`, every 32 frames, `try_lock` so
   the audio thread never waits), read by `live_playheads` every 30 ms; a line per voice playing the slot shown,
   faded over the release; inside the crossfade a second line (`--warn`) fades in at the same distance before the loop
   start while the first fades out, as `SlotPlayer` blends them; Play and Hear the loop draw theirs from `playback_position`, mapped through the loop
   as `SlotPlayer` plays it. **Follow the keyboard** (localStorage `tontools.editFollow`, on by default): each new
   note (highest `id`) shows the slot it plays. **Amp
   Envelope** (`components/AmpEnvelope.vue`, `sampler::Envelope { delay, attack, hold, decay, sustain, release }`,
   seconds, linear segments; localStorage `tontools.editEnvelope`, default 5 ms attack, full sustain, 0.4 s release):
   for listening only, a multi-sample holds no envelope (the device's AMP page does); drawn as on the AMP page, points
   dragged (cube-root time scale per stage, the shape stretched to the box, stretch frozen during a drag) or values
   typed; sent with `arm_elmulti` (`Instrument.envelope`; `None` elsewhere = 2 ms attack, 0.4 s release) and
   `play_held`; a held voice on the same sample takes a changed envelope at once, a released one goes from the
   level reached down over the release. **Copy** ("This loop to the N other layer(s) of <note>" / "This loop to all N other slot(s)", in a Find / Copy block above the waveform) (`store.applyLoopTo(scope, keepManual)`, six at a time,
   `fit_loop(path, trims, start, end, crossfade)`, `loop_finder::fit_loop`; next to Find Loop, above the waveform; a slot it changes loses its "by hand" mark;
   always shown, disabled with the reason when the slot has no loop or is alone): the shown slot's loop carried over
   to the other slots (the same note at other velocities, or other notes rendered with the same timing), each point
   moved onto that sample's nearest rising zero crossing within 3 ms, the crossfade shortened to fit, the match
   scored like Find Loop (colours in the grid); a sample too short is left as it was. "Every slot" asks first, and
   whether to replace the loops set by hand too. **Find Loop** (`loop_finder.rs`, `find_loop(path, trim_start, trim_end)`): per slot, or "Find loops…" for every
   slot (three at a time; slots that already loop are kept unless the user says to replace them). The held part (level every 10 ms smoothed over 300 ms) =
   from 100 ms after the level first comes within 3 dB of the sound's typical level (median where it sounds, down to
   20 dB under the peak; a swell in the middle must not move the start) to the last moment it still is; at least
   0.4 s, and not a fade (last fifth 6 dB under the first), else no loop (one-shot, drum, piano: left as it is). Loop end among rising zero crossings
   of the channels' mean in the last 30 % of the held part, loop start among those at least **Shortest loop** (field next to Match the timbre, localStorage
   `tontools.editMinLoop`, 2 s by default, never under 0.1 s) or a quarter of the held part before, capped at the
   longest the held part allows; score = waveform difference over 256 frames around both points + level difference (50 ms RMS);
   crossfade 10-100 ms when the score is not near 0. **Match the timbre** (checkbox next to Find Loop and in the "Find loops…" dialog, one setting, localStorage `tontools.editMatchTimbre`, on by default; also for "Find loops for every slot" and the score of a copied loop): the brightness before the end and after the start (`loop_finder::Timbre`: energy above 2.5 kHz, two one-pole high-pass filters, over the whole energy, as an amplitude ratio; mean of the log ratios over 0.1, 0.35 and 1 s each side, so the passages joined count, not only the instant; running sums, no FFT) must match too, its log ratio added to the score; when it still differs by 0.05 or more (a sound that keeps evolving), the crossfade is a long one, 0.5 + 20 × the gap s, 3 s at most (a 3 s fade checked by ear to mask the change), at most a third of the loop. Quality `good` < 0.05 ≤ `fair` < 0.25 ≤ `poor`. The result is
   written into the slot (loop mode Forward), saved only with Save. "Hear the loop" (`play_held(path, slot,
   held_secs)`, `sampler::render_held`) plays the slot as it is now on a note held 4 s. **Loop point** (`play_loop_point(path, slot)`,
   `sampler::render_loop_point`): only the join, over and over until stopped: 2 s before the loop end, the wrap with its
   crossfade, 2 s after the loop start, 10 ms fades, 0.4 s of silence, the buffer played looped; played again 150 ms after
   the loop changes; its playhead mapped from `LoopPointPlay { start_frame, pre_secs, post_secs }`. Keys in Edit: ← → key
   zones, ↑ ↓ velocity layers (each slot reached plays its loop point, one without a loop stops it), Space plays / stops,
   Esc stops; fields and the letter keys left alone. No FFT.

3b. **Preview** — auditions a multi-sample through ready-made note sequences. `templates.rs` builds a sequence
   (`keys`, `bass`, `pads`, `chromatic`, `velocity_ramp`; `NoteEvent { beat, note, velocity, beats }`) for the
   multi-sample's pitch range, folding notes by octaves into it. `sampler.rs` renders it offline to stereo 48 kHz:
   nearest key zone by pitch (tie → lower), highest velocity layer whose `velocity` ≤ vel/127 (the softest under the
   lowest threshold, wherever the file lists it), first sample slot,
   cubic resampling by `2^((note − key_center)/12)`, trims, `Forward` loops with crossfade and
   keep-looping-on-release, linear release, peak scaled to 0.89 when it would clip. Slots are loaded on demand
   (decoded by symphonia: hound refuses the factory library's data chunks one byte too long)
   into one `SlotCache` per `.elmulti`, and every render of the session is kept in the managed `PreviewState`,
   keyed by (path, template, bpm, release), so switching multi-sample or sequence while playing is instant after
   the first render; `continue_playback` resumes the new buffer at the old one's position (the audio `Player`
   reports `position()` and starts a buffer at an offset), which is how two sounds get compared on the same notes.
   The last render serves replay and WAV export. Commands: `list_elmultis(dir)`, `list_preview_templates`, `preview_sequence(template, path?)` (the notes
   alone, shown as a piano roll coloured by velocity as soon as a sequence is chosen), `start_preview(path, template, bpm,
   release_secs)` (thread; emits `preview-progress` { phase, done, total } for "Loading samples" then "Rendering
   notes", then `preview-done`; plays through the audio `Player`'s `play_buffer`), `replay_preview`,
   `export_preview(path)`. The device's exact mapping rules are undocumented: these are assumptions, stated in
   the view.

3c. **Thin Out** ("Save a lighter copy…" in Edit, `components/ThinDialog.vue` over `stores/thin.ts`; no tool of its own) —
   derives a lighter multi-sample from the `.elmulti` opened in Edit without re-rendering (`thin.rs`); Edit then opens the copy.
   A reduction = `ThinOptions { step, layers }`, the same two numbers as the Generate detail levels, so the
   built-in ladder (`thin::levels()`, derived from `presets::builtin_presets()`, XLite → XHigh) is offered as
   "levels"; levels finer than the source are greyed out, and "Custom" exposes the two numbers. Key zones: for
   each ideal pitch `lowest + k × step` the nearest source zone is kept (tie → lower), pitch and key center
   untouched. Velocity layers: the source layers of a zone are split into `layers` groups of nearly equal size
   (`pick_layers`): threshold = the group's first layer, sample slots = the group's middle layer (even → upper),
   so the ranges still partition 0..1. Output `<parent>/<Name>/<Name>.elmulti` + copies of the kept samples
   (`.tontools-part` then rename; files prefixed `<old sanitized name>_` are renamed to the new prefix); the
   destination must not exist nor sit inside the source folder; the source is never touched. Commands:
   `thin_levels`, `inspect_thin(path)` → `ThinSource` (zones, min step, max layers, distinct samples, bytes,
   missing), `plan_thin(path, options)` → `ThinPlan` (per zone / layer `kept` flags for the preview grid, counts,
   bytes), `start_thin(path, options, parent, name)` (thread; `thin-progress` { done, total, file } then
   `thin-done`).

3e. **Normalize** ("Normalize…" in Edit, `components/NormalizeDialog.vue` over `stores/normalize.ts`, `normalize.rs`;
   no tool of its own) — brings a multi-sample's loudest peak to a
   target (−0.3 dBFS by default) without changing how loud its notes are next to each other. Modes (`NormalizeMode`):
   `per_layer` (one gain per velocity layer, layer n = the n-th layer of every key zone: its loudest note reaches the
   target, the notes of a layer keep their levels, soft layers come up to the loud ones) and `whole` (one gain for
   everything). Mode and target kept in localStorage `tontools.normalize`, shared with the option of Slice. A peak is
   measured on the whole file (trims included, so nothing clips); a file played by several layers takes the smallest of
   their gains (`shared`); a gain under 0.1 dB is not applied. Samples rewritten with the same channels, rate, bit depth
   and format (TPDF dither at ≤ 16 bits), metadata chunks carried over as they are; WAV only (hound). Output
   (`NormalizeOutput`): `new_folder` (`<parent>/<Name>/`, "<name> NORM" by default, samples renamed to the new prefix as
   Thin Out does, refused when it exists or sits inside the source) or `in_place` (files replaced through
   `.tontools-part`, after a native confirmation: projects that loaded the multi-sample play the same files). Any file
   that cannot be read refuses the run. Commands: `inspect_normalize(path)` (peaks, `normalize-progress` phase
   "Measuring"), `plan_normalize(source, options)` → `NormalizePlan` (per layer peak and gain, per file gain, `changed`,
   `shared`, `unreadable`), `start_normalize(path, options, output)` (thread; measures again, `normalize-progress` then
   `normalize-done`; in place, Edit's and Preview's decoded slots of that multi-sample are dropped). The dialog: per layer
   table, warnings for peaks above 0 dBFS (a float render keeps them, the device will likely clip them), every note in
   one file (one gain whatever the mode), files shared by layers, gains above +24 dB (the noise comes up as much); Edit
   then opens the result (the copy, or the same file with its new levels).
   Both dialogs work on the file as saved: with changes not saved, they offer Edit's Save dialog first.

3d. **Record Test** (`RecordTestView`, `stores/recordTest.ts`, `record.rs`; status `experimental`) — the first brick of
   a multi-sample recorded live (a hardware instrument, or Live listening to MIDI): Tontools plays one note on a MIDI
   output (`midir` `MidiOutput`, `list_midi_outputs`, ALSA's "Midi Through" hidden, channel 1-16) at velocities 40, 80,
   127 (`VELOCITIES`), each held `note_secs` then `gap_secs` of silence, after 1 s of silence for the noise floor, while
   recording an audio input (`list_audio_inputs`, cpal input, the default first; 48 kHz when offered, stereo then mono
   first, float first, else the device's default config, reported). The frame a note is sent at = frames received at the
   last input callback + time since it. Every channel is written to `<app data dir>/record-tests/test-<unix secs>.wav`
   (32-bit float). `analyse` measures the noise (RMS and peak from 0.1 s to the first note), the onset threshold
   (−60 dBFS, or 6 dB over the noise peak), and per note the delay to the first frame above it and the peak up to the
   next note. `start_record_test(params)` runs in a thread (`record-test-progress` { phase, elapsed, total } about every
   100 ms, then `record-test-done`); all notes off (CC 123) is sent when the output closes, even on an error. Input
   callback errors are counted (`input_errors`: lost audio). The settings are kept in localStorage. No virtual MIDI port
   yet (Live would need one).

4. **SD Card Backup** — mirrors the whole Tonverk SD card into one folder on disk (`User/`, `Elektron/`, `.system/`…,
   same layout as the card; OS folders at the root such as `System Volume Information`, `$RECYCLE.BIN` are left out).
   No history, no timestamped folders: the same destination is reused. A file is copied when its size differs
   or its mtime differs by more than 2 s (exFAT granularity); unchanged files are skipped. Files missing from
   the card are listed by the scan (`extra`) and **kept unless the user ticks the confirmation** for that run
   (`delete_extras`), in which case they are removed after the copy and empty folders pruned. Only a card is
   accepted as source (`backup::card_root`, see Conventions).
   A database on the card that lost files (`sst::incomplete`, any folder holding a `CURRENT`) is listed in `damaged`
   (`DamagedDatabase { rel, reason, kept, backup_whole }`, shown as a warning): when the backup holds that folder, none of
   its files is replaced or deleted, so a whole copy is never overwritten by a broken one. OS junk (`.DS_Store`, `._*`,
   `Thumbs.db`…) is skipped. Copies go through a `.tontools-part` temp name then rename, and keep the source
   mtime. Cards are detected among mounted volumes by `Elektron/` + `User/` at the root (`sysinfo`).
   `scan_backup` previews (`backup-scan-progress` { phase, done, total } about every 100 ms: "Finding files on the card", "Comparing with the backup" with a total, "Looking for files gone from the card", also sent by the scan at the start of `start_backup`; the scan is a `shallowRef` and the front adds "Preparing the list"; the view shows the files to copy as a folder tree, opened by default down to the folders that hold files (those stay folded), each folder with its new / modified counts and size, chains of single sub-folders merged, 500 files at most per unfolded folder; `modified` = replaces an older copy), `start_backup` runs in a thread (`backup-progress` / `backup-done`), `cancel_backup`
   stops between files. The source is the app's card; the last backup folder is kept in
   `<app config dir>/backup.json` (`{ dest }`).

5. **Storage Report** — WinDirStat-style treemap of a folder (by default the card root, any folder
   accepted). `start_storage_scan(root, fresh)` (`storage.rs`, thread) builds the tree from the folder's shared index
   (see "The shared file index" below; the Scan button walks again), skipping the same OS junk as the backup. It emits
   `storage-progress` `{ phase, done, total }` ("Finding files" with `total` 0 while it walks, then "Preparing the
   display" with `total` 0 while sorting and transferring), then
   `storage-done` with `StorageReport { root, tree, total_bytes, file_count, dir_count, by_category, largest }`.
   `tree` is a `StorageNode { name, rel, size, is_dir, category, children }` with children sorted by descending
   size. Categories (`FileCategory`): `sample` (wav/aif/aiff/flac), `multi_sample` (.elmulti), `project` (anything
   under a top-level `Projects/` or `User/Projects/`), `midi`, `other`. `largest` = top 50 files. The squarified layout lives in
   `components/Treemap.vue` (files coloured by category, folders nested up to 4 levels, click a folder to zoom,
   breadcrumb to go back up; one DOM element per cell is the cost on a big folder, so about 3000 cells at most are
   drawn, the smallest children of a folder sharing one "N smaller items" cell, and the cells sit under a `v-memo`
   with the highlight as a separate overlay, so a mouse move never re-renders them); the store keeps the zoom path and the hovered node in `shallowRef`s (the tree is big and
   never mutated, deep reactivity would cost seconds). Next to it, `components/StorageTree.vue`
   is an ncdu-style listing of the folder shown in the treemap: children biggest first, folders unfold in place
   (the view keeps the set of unfolded `rel` paths), bars relative to that folder. Hovering a row outlines its cell in
   the treemap (`highlight` prop; the nearest drawn ancestor when the node itself is not drawn).

6. **Project Inspector** — opens a Tonverk project (`User/Projects/<Name>/`, a RocksDB database) read-only and
   lists what it references. `src-tauri/src/sst.rs` parses the block-based SST files directly (footer, index with
   delta-encoded handles, Snappy blocks via the `snap` crate (any other compression is refused on purpose: the Tonverk
   only writes Snappy, so it means another tool rewrote the project, and the error says to open and save it on the Tonverk), point and range deletions applied in one sweep in key order — the card's `.system/active_project` holds ~1 M keys
   and ~40 k ranges —, newest sequence number wins across files); the RocksDB C++ library is never linked. `wal.rs` reads RocksDB's log format (32 KiB blocks,
   fragments with a masked CRC32C, torn tail = end, as point-in-time recovery): the `MANIFEST` named by `CURRENT` (version
   edits: live SST files, log number, next file number, last sequence; unknown tags fail it unless safe to ignore) and the
   write-ahead logs (`*.log`, write batches: put / delete / range delete on family 0, one sequence number each). `sst::open`
   reads only the live SSTs (every SST when the `MANIFEST` cannot be read or names a file that is not there), then replays
   the logs not flushed yet (number ≥ the log number), so changes the device did not write out are read; a log that cannot
   be read (unsupported entry, first record corrupt) sets `unreadable_log` and produces a warning. `sst::incomplete(dir)`
   tells a database that lost files ("MANIFEST-000058 is missing", or a live SST gone): the device deletes the old files
   when it saves, and switched off too soon the new ones never reach the card. `project::inspect` then fails with
   `INCOMPLETE_PREFIX`. `Database` also keeps the
   `manifest` and `last_sequence`. **Writing** (`wal::append(dir, ops)`): one write batch in a new write-ahead log,
   as RocksDB would have written it (file number after every file of the folder and the `MANIFEST`'s next file number,
   sequence = last sequence + 1, `.tontools-part` then fsync and rename), so the device replays it the next time it opens
   the database and writes it into its tables; nothing else in the folder changes. Refused when the folder is
   incomplete, the `MANIFEST` or a log cannot be read; the database is read back and must hold exactly the old entries
   plus the batch, else the log is removed. `project::relink(dir, [Relink { wavetable, id, path }])` uses it to point
   samples / wavetables at other files of the card (`ProjectV15`: `samples/<id>/data/data` = the path; `ProjectV19`:
   `samples/<id>` = 0x02 + varint length + path, `wavetables/<id>` = the path, the current value checked to have that
   layout first); refused for the active project (its working copy would overwrite the change), a read-only card, a
   path that is not a file under `User/` or `Elektron/`, an unknown entry or format. Checked on copies of real 1.4 / 1.5
   projects (one key changed); not yet on the device. `project.rs` decodes the key tree (paths such as
   `/project/data/samples/<id>/data/data` = sample path relative to the card root, and
   `/project/data/sample_mappings/<m>/…` = the multi-samples embedded in the project with key zones, velocity
   layers, sample slots, loop and trim fields, and `loaded_from` = source `.elmulti`/`.eldrum` as a device path
   `/mnt/sdcard/…`, exposed relative to the card root and checked for existence; the layout is documented at the top of the file) into
   `ProjectInfo { dir, name, version_tag, firmware, format_supported, mappings_decoded, card_root, samples[], wavetables[], mappings[], missing_samples, warnings, created,
   last_saved, project_bytes, user/factory_sample_bytes/count, patterns, sequences, songs }`. Each sample and wavetable
   carries its `pool_slot` as the device shows it (the id is the slot: sample `038`, wavetable `W021`; pools of 1023 and
   127, manual 5.2.6; ids from 8191 down are samples an instrument brought, outside the pool: `None`), shown in a "Pool"
   column; the missing list marks the ones no track plays. `unknown_sounds` (`UnknownSound { table, id, label, uses }`,
   `ProjectV19` only, 0 = nothing loaded left out): what a track's current machine plays by a number its table does not
   hold, grouped by table and number ("sample 057", "multi-sample #2"), shown in "Sounds the project no longer holds".
   A `ProjectV15` project gets a warning: 1.5.0 converts it for good the first time it opens it. Kit n = pattern n is
   the manual's model too (chapter 9: "a pattern contains up to 12 presets", "the active pattern's kit").
   **Where a sound plays** (`SoundUse { pattern, track, machine, subtrack, oscillator }`, on every sample, wavetable and
   multi-sample as `uses`, shown as "Played on" and in the Health Check): read from the kits, one per pattern (kit n =
   pattern n, `A01` = 0 … `H16` = 127), `/project/data/kits/<k>/data/presets/<TTNN>/data/parameters/<p>` = an `f32`
   (`/data/data` under it in `ProjectV15`); node `TT04` = the machine of track TT, audio tracks 1-8 only. Parameter 0 =
   SRC machine, named as in the manual (OS 1.5.0, appendix A.2; `tvpst::machine_name`, constants `tvpst::SINGLE_PLAYER`…),
   with the parameter holding its sound: 0 Single Player (also when absent) 7 → `samples`, 1 Multi Player 86 / 2 Subtracks
   168 → `sample_mappings`, 3 MIDI none, 4 Grainer 715 → `samples`, 5 Wavefinder 940 / 941 → `wavetables` (oscillators
   1 / 2), 6 Waveswarmer 1045 → `wavetables`, 7 Stretcher 1136 → `samples` (3, 4, 6, 7 and their parameters from a
   community study of 1.5.0 projects, one machine per track). Only the current machine's parameter is
   read (a kit keeps the others), a number naming no table entry is ignored, a drum subtrack = the key zone holding the
   sample (checked on real drum sets: `8_Clave…` on subtrack 8). Undocumented by Elektron, deduced from real projects
   and stated in the UI. Not read: sample locks on sequencer steps (their layout, found on real projects and not yet
   checked on a controlled one, is noted at the top of `project.rs`). When the project
   sits in `<card>/User/Projects/`, each sample is checked for existence on the card and weighed. Dates come from
   the folder, not the database: `IDENTITY` mtime = creation (written once), newest of `CURRENT` and `*.sst` =
   last save. A multi-sample loaded on several tracks is stored once per track; the view marks repeated names `×n`. Kits, presets and
   sequencer data are not decoded. Commands: `list_projects(card)`, `inspect_project(dir)`,
   `duplicate_project(dir, new_name)` (plain copy of the folder next to itself through the work folder
   `<card>/.tontools-duplicate/<name>`, never inside `Projects/`: the device lists every folder there as a project and fails
   to open one that is not; `<name>.tontools-part` folders older versions left in `Projects/` are removed on the way;
   mtimes kept; samples are shared, not copied), `rename_project(dir, new_name)` (folder rename),
   `active_project(card)`. Names are checked case-insensitively against sibling folders (exFAT). The card's
   `.system/active_project` is another RocksDB database (`ActiveDbV2`): its
   `/project/data/info/data/saved_project_name/some` is the project loaded on the device, which remembers it by
   name, so **renaming the active project is refused**; duplicating it is fine. Formats: `ProjectV15`
   (firmware before 1.5.0, a key tree) and `ProjectV19` (1.5.0, `project::SUPPORTED_FORMATS`), where objects are packed into one
   value per key in the `postcard` encoding (serde; layout at the top of `project.rs`): `samples/<id>` = 0x02 + varint
   length + path, a new `wavetables/<id>` table = the path as is, and each `sample_mappings/<m>` decoded whole
   (`packed_mapping`: zones, layers, slots with loops and trims, sample 0 = empty pad, then `loaded_from` and the name).
   A blob that does not parse falls back to reading its tail (name and source only): `mappings_decoded` false,
   `slot_uses` 0, a warning, and the view hides those columns. The database
   holds no firmware version: `firmware` ("before 1.5.0", "1.5.0 or later") is derived from the tag, shown in the
   Inspector and in the Health Check's details ("project X (firmware 1.5.0 or later)"). Any other tag sets
   `format_supported` false.

7. **Card Health Check** — one read-only pass over a card (`health.rs`), run by the app itself, never by a button:
   `run_card_check` (managed `HealthState { card, last, running, again }`) runs once `index_card` has read the card,
   and again whenever its index changes by itself (`card_index_changed`, from `IndexState::on_change`: another
   program, a write of Tontools, the card put back); a change during a check runs it once more at the end; only
   what changed is read again (shared index and read cache). It runs in a thread and emits `health-progress`
   { phase, done, total } then `health-done`; `last_card_check(card)` gives the last outcome to a store created
   later. `stores/health.ts` follows them from launch (`detect` in `App.vue`), keeps the report shown while a new
   check runs (folds kept), and `components/IndexWalkBar.vue` shows the check after the walk ("Checking the card ·
   <phase>"). The check reads every
   project (`project::inspect`), every `.elmulti` (`elmulti::read`), every preset (`.tvpst` under `User/` and the factory ones under
   `Elektron/`, `tvpst::references`: TOML, files referenced by absolute `/mnt/sdcard/…` path, every such string taken as
   a reference; checked on the 175 factory presets: Single Player, Multi Player and Subtracks machines) and every WAV header (`wav::peek_format`, a
   tolerant RIFF walk because hound chokes on odd-sized chunks), and reports `Issue { kind, severity, path, detail,
   size }` grouped in `by_kind`. Kinds: `missing_project_sample` (played by a track, or the
   project's multi-samples could not all be decoded), `unplayed_missing_project_sample` (warning: still in the pool, no
   track plays it; sample locks not read; the device still reports it), `unknown_project_sound` (warning, one per
   project / table / number, path = the project folder), `old_format_project` (info, `ProjectV15`, links to Backup), `not_a_project_folder` (warning: a folder of
   `User/Projects/` without a project database, which the device lists as a project and fails to open), `missing_mapping_source`, `missing_elmulti_sample`,
   `unreadable_elmulti`, `missing_preset_sample`, `unreadable_preset`, `unreadable_project`, `incomplete_project` (error: `sst::incomplete`; the detail says whether the device's working
   copy still holds it, the project being the active one: load no other project, save it under a new name; else restore
   it from a backup), `unsupported_project` (a
   format Tontools does not know: nothing it uses could be listed), `unflushed_project_log` (its write-ahead log could not be read), `unreadable_wav` (errors / warnings), `not48k`,
   `junk_file`, `asd_file` (info). `missing_project_sample` covers project wavetables too. `Issue.places` lists where a project plays a missing
   sample or a multi-sample whose source is missing ("A02 track 5 (Single Player)", `SoundUse::label`), shown under the row.
   Every missing file (project, `.elmulti`, preset, multi-sample source) gets `Issue.found_at`: files of the same name
   under `User/` (audio, `.elmulti`, `.eldrum`; case-insensitive), likeliest first (same parent folder name, then most
   leading folders in common, then path order), 5 at most (`same_name_candidates`), shown as "same name at …".
   Pool slots appear in the detail ("sample pool slot 038", "wavetable W002 of project X").
   `unused` = audio files under `User/` referenced by no project sample or wavetable table, no
   `.elmulti` slot and no preset (paths compared case-insensitively, exFAT), largest first; the UI stresses that "unused" means
   "never loaded", not "junk". It writes nothing. `Issue.project` = the project folder name on findings about a project.
   The view (`stores/health.ts`, `HealthView`) tells the story rather than listing kinds: a few summary sentences (projects
   that cannot be read, that play files found nowhere, that point at moved files, with unknown sounds; card file
   errors), then one card per project with something to fix (open by default, worst first; a line per kind with a one-line
   hint, the fine print behind an ⓘ (`KIND_NOTE`); file rows = file name, then "moved into STRINGS/" (only the folders
   that changed, from `found_at[0]`) or the folder it was expected in, then the patterns and tracks), one line for the
   projects saved before 1.5.0 (Backup link), "Card files" grouped by kind (folded, with Clean up / Convert links), and
   "Unused audio" folded into a summary, unfolding into folders (three levels below the card root, biggest first) then
   their files. A search field filters everything (path, detail, project, places, same-name files; every word required,
   case ignored) and opens what matches; "Expand all" acts on the projects and the card file groups.

6b. **Samples** (`SamplesView`, `stores/samples.ts`, `library.rs`, `decode.rs`) — browse and audition every audio
   file of the card like Ableton Live's browser: one tree on the left, folders and files mixed in natural name order
   (`Intl.Collator` numeric, case-insensitive: "Kick 2" before "Kick 10"), the two top folders too (Elektron, User), a highlighted row (`cursor`), the
   last-played sample's waveform and details on the right (and the highlighted folder's count and size). Files of `User/` and the factory library in `Elektron/` (`library::ROOTS`), WAV / AIFF / FLAC, junk skipped.
   The tool browses the app's card by default and follows it, until "Choose folder…" picks any folder on disk (the
   card button goes back; `followsCard`, `root` in the store): a card root lists `ROOTS`, any other folder is listed
   whole, paths relative to it, top-level files included; the used / unused row and the card's loops only apply on the
   card. `list_samples(root, fresh)` reads the folder's shared index (`library::list_in`; Refresh walks again), the walk
   reported as `samples-progress` { phase: "Finding files", done, total: 0 } about every 100 ms, shown as a progress bar with a last "Building the tree" phase while the front builds the folder tree, in `shallowRef`s;
   `sample_metas(root, rels)` reads headers for the files shown, 200 at a time, once each; `used_samples(card)` runs
   in the background (project sample tables, every `.elmulti` slot and preset in both folders, lower-case paths) for
   the used / unused badge. `audition_sample(root, rel, points)` plays at once and decodes meanwhile: it reads the header
   (`library::prepare`), starts the `Player` on an `audio::StreamBuffer` (sized from the header, memory allocated in
   64 K-sample blocks as the decoder gets there; the source plays silence without moving its playhead if it catches
   up with the decoder, and ends where the decoder stopped), and a decoder thread (`decode::stream` with `symphonia`
   0.6, which also reads the odd WAV layouts hound refuses) fills it and builds the peaks (`decode::Peaks`: (min, max)
   per column, plus `bands`, the peak level of the lows < 200 Hz, mids and highs > 2.5 kHz of the mono mix through
   4th-order Linkwitz-Riley crossovers), sent about every 100 ms as `audition-wave` { token, peaks, bands, done }. A newer audition stops the previous decoder; Stop
   does not (a later click in the waveform still finds the whole sound). A header without a length is decoded whole
   first. 6 min of 48 kHz stereo: first sound after ~0.2 ms instead of 3.5 s (debug build). Playback goes through the `Player`'s `audition` (quick switch: the new sample at full volume after a 1 ms fade-in, the old one
   faded out in 25 ms, `AUDITION_OUT`, both sample by sample inside the source so no click; the Preview keeps its
   slow 150 / 900 ms crossfade; the output stream lingers 8 s after the last sound so the next one keeps its attack) and returns the waveform,
   drawn as an SVG like a DJ player's waveform, in one of two modes picked above it (kept in localStorage):
   **3Band** (one path per band, lows behind, highs in front, tokens `--band-low|mid|high`) or **RGB** (the (min, max)
   envelope, each column coloured lows → red, mids → green, highs → blue, scaled by the strongest band and rounded to 8
   steps so same-colour columns share a path; colours from the sound, the one exception to the token rule, on
   `--wave-bg`, dark in both themes), with the playhead (`playback_position`, polled every 50 ms). A click in the
   waveform plays from there: `seek_audition(rel, secs)` uses the last decoded sample kept in the managed
   `AuditionState` and `Player::seek_buffer` (12 ms crossfade inside the sound, or a restart from there once it ended). Longer than ~50 M
   samples (≈ 9 min of 48 kHz stereo) is refused. Paths are relative to the folder browsed and checked (`library::resolve`: no `..`,
   no absolute path). As in Live, any move in the browser stops the preview (`stop_audition`, which also bumps
   `AuditionState.generation` so a sample still decoding is never played once the user moved on). Keys: ↑ / ↓ move the
   highlight and a file plays as soon as it is highlighted, → unfolds a folder
   (or steps into it), ← folds it (or goes up to the parent), Enter / Space unfold, play or stop, L or the Loop button repeats the sample (`set_audition_loop`, applied to the sound playing without a restart: `Control.looped` is read at every wrap), Esc stops. **Auto loop** (`loop_hint.rs`): unless the user forced it (Loop button / L, for the
   session; "back to auto" returns to the automatic choice), the preview loops when the first clue found says so: the
   file's metadata (WAV `acid` one-shot flag, WAV `smpl` loops, AIFF `INST` sustain loop; read by walking the chunk
   headers, `source: metadata`), then a `.elmulti` or project playing it with `loop-mode = Forward` (`Usage.looped`,
   from the background `used_samples` pass), then its name (file name, then folders from the nearest: loop words and
   tempos such as "120bpm" beat one-shot words, which beat instrument names; `source: name`, shown as a guess).
   `audition_sample(…, looped: null)` starts the sample following its own hint; the front corrects it live
   (`set_audition_loop`) when a multi-sample loops it. Level 3, analysing the audio (tail level, bar-length fit), is not
   done. Files converted by an older Convert to 48 kHz lost these chunks (the current one keeps them); leaving
   the tool stops the sound. Search (≥ 2 characters) replaces the tree with a flat list matching the whole path,
   500 results at most, navigated with the same keys.
   **Presets**: `.tvpst` files are listed with the samples (`library::PRESET_EXT`; `sample_metas` gives `preset`
   { machine, key_zones, samples } instead of a header, shown as the row's machine with a keyboard or drum icon).
   Highlighting one plays nothing: `arm_preset(root, rel)` reads it as a multi-sample (`tvpst::sound`: the embedded
   `gen_multi_mapping_slot` / `gen_drum_mapping_slot`, or one key zone at C4 holding `gen_oneshot_sample_slot`;
   sample paths made relative to the card root, found as the parent of the preset's nearest `User` / `Elektron`
   folder; Grainer, Stretcher, Wavefinder, Waveswarmer and MIDI refused, machines read from `gen_machine` (same numbering
   as the projects): 0 Single Player, 1 Multi Player, 2 Subtracks, 4 Grainer (keys `gen_granular_*`), 5 Wavefinder (`gen_wavetable_*`, two oscillators `_osc1` / `_osc2` with `gen_wavetable_slot_oscN`)), decodes the first slot of every layer (`slot_audio::instrument`: the files not decoded yet may add at most `live_max_bytes()` of f32, half the free memory read by `sysinfo`, at least 1.5 GB; measured from their headers before decoding, checked again while decoding, the files decoded dropped on a refusal) and arms it on the audio
   output (`live.rs`, `LiveState`). It is then played from the computer keyboard as in Ableton Live, by physical key
   (`KeyboardEvent.code`, `KEY_NOTES` in `stores/samples.ts`): the middle letter row = white keys from C3 (Q on AZERTY,
   A on QWERTY), the row above = black keys, the octave set at arming to the one whose 17 keys cover the most key zones
   (nearest to C3 among equals; a drum kit's pads sit on C4…C5), W / X on AZERTY (Z / X on QWERTY) = octave down / up, velocity 100; a drum kit (8 samples at
   most) gets 8 pad keys instead, Q S D F G H J K (`DRUM_KEYS`) playing its key zones in order, no black keys, no octave (a kit, `Instrument.exact`, plays only notes on
   a pad's own pitch, from a MIDI keyboard too);
   the panel draws the same keys (clickable) with their labels from `src/keyboardLayout.ts`: the keys pressed anywhere
   in the app without modifiers (kept in localStorage), else `navigator.keyboard.getLayoutMap()` (Windows), else the
   desktop's layout (`keyboard_layout`, `keyboard.rs`: KDE `kxkbrc` then GNOME `gsettings`, Linux only; Wayland gives
   apps no way to ask) mapped to AZERTY / QWERTZ / QWERTY (variants that move letters, bépo, Dvorak…, count as unknown),
   else the interface language. `live_note(note,
   velocity)` (0 = off) and `live_all_off` (window blur) feed `live::LiveSource`, the voices the instrument's
   own audio output plays (`live::open`: a cpal stream on its own thread, buffer fixed at 256 frames, the device's
   default if refused, rendered at the device's rate; rodio's default buffer added ~75 ms; a stream that reports an error is closed
   and opened again on the same source, voices kept: on ALSA a stream that ran dry under load (Find loops) stays dead, POLLERR for good), apart from the `Player`: events read every 32 frames, voices
   through the sampler's `SlotPlayer` (same zone / layer choice, transposition, trims, loops), 2 ms attack, 0.4 s
   release, 32 voices, a limiter holding the mix to 0.9 (peak envelope, 1 ms down, 200 ms back up: a chord is
   turned down, not clipped), soft clip above 0.95 for what slips through. Leaving the preset, the folder or the tool calls `disarm_live`. A warning
   says only the samples are heard: effects and the synth parameters (tune, filter, envelopes, LFOs, arpeggiator,
   values 0..1 whose scale Elektron does not document) are left out.
   Under it, the preset's category and tags, then its **setup** (`preset_setup(root, rel)`, `preset_setup.rs`):
   sections (Sound, Oscillator 1 / 2 for a Wavetable preset (wavetable file name, position, tune, level, modulation),
   Vibrato (left out when the machine has none), Amp envelope, Filter, Modulation envelope, LFO 1 / 2, Velocity and key tracking, FX 1 / 2
   named after their parameters such as `fx2_compressor_*`, Track LFO 1 / 2, Controllers, Arpeggiator; a Drum preset
   has these per pad, `group` = "Pad n (sample)", one pad shown at a time), the Amp envelope, Filter and Modulation envelope cards draw their envelope (delay, A, hold, D, a fixed
   sustain stretch, R, each stage when it exists; widths from the settings' positions, `Param.num`, not a time scale), inactive ones folded (destination empty
   or `0`, or depth at the centre: 0.5 or 64/127). Values: percentage of the range, signed from the centre for
   two-sided settings, `#n` for undocumented list choices, integers as written; then every parameter as written
   (`groups`, in file order: `toml` is built with `preserve_order`).

6c. **Kit Generator** (`KitView`, `stores/kits.ts`, `kit.rs`) — draws drum kits at random from the card's one-shots,
   plays them, saves one as a drum set. `kit_pool(card, user, factory)` lists the pool (`library::list_in` on the card's shared index, `User/` and / or
   `Elektron/`): audio files up to 3 MB (`MAX_ONE_SHOT_BYTES`), minus loops (`loop_hint::from_name`), presets, anything
   under a `Multi-sampled…` or wavetable folder and rendered slots (`Name_C#4_v127`); each with a `Role` (`kick`,
   `snare`, `clap`, `rim`, `closed_hat`, `open_hat`, `tom`, `cymbal`, `perc`) from its name, then its folders nearest
   first (words split on non-letters and inside glued words, "SnareHigh"; a few long words also as prefixes, "kickdrum";
   a hat word with "open" / "oh" = open hat). Modes: **Drums** (each pad draws from its role, 8 roles editable per pad,
   kept in localStorage with the mode, the kit count and the folders) and **Chaos** (any one-shot). Roll draws N kits
   (1…12) at once, every pad not locked; a kit or a pad can be drawn again alone (dice icons, Lucide `Dices` / `Dice5`).
   The active kit is armed on the live output (`arm_kit(card, pads)`: 8 card-relative paths or null, decoded through the
   managed `KitCache`, shared by all kits, dropped down to the kit asked for past 600 MB; `preload_kits` decodes the
   other kits after a roll). Arming when an output is open swaps the instrument on it (`live::Output::swap`, read with the
   events: no gap, ringing notes finish), so switching kits (click, ← / →) and replacing a pad are heard at once; arm
   commands share `install` with `arm_preset`. Replacing (Ableton's hot-swap): a pad's Replace button opens a list of the
   pad's role (or every one-shot), searchable, 500 rows at most; every file highlighted (click, ↑ / ↓) is put on the pad
   at once, Enter / double click keeps it, Esc puts back the one before. Pads play from Q S D F G H J K (`DRUM_KEYS`), a
   click, or C4…C5 on the MIDI keyboard. `save_kit(card, name, pads)` writes `<card>/User/Drum Sets/<Name>/<Name>.eldrum`
   + copies `<pad>_<file>` (through a `<Name>.tontools-part` folder; refused when the name exists, case-insensitive, or
   the card is read-only). `.eldrum` = the `.elmulti` TOML under `# ELEKTRON DRUM SET MAPPING FORMAT`: 8 key zones on
   C4 D4 E4 F4 G4 A4 B4 C5 (`PAD_PITCHES`), one layer at velocity 0.0, one slot without loop mode, `sample = ''` for an
   empty pad (as the device writes it).

7c. **Relink Missing Files** (`RelinkView`, `stores/relink.ts`, `relink.rs`; status `experimental` until checked on the
   device) — `relink_plan(card, fresh)` lists every project with missing samples / wavetables (`MissingFile
   { wavetable, id, pool_slot, path, played_on, candidates }`, candidates = same-name audio files under `User/` and
   `Elektron/`, `health::same_name_candidates`) or that cannot be read, with `blocked` set for the active project, an
   unsupported format or an unreadable log. Each row starts on its likeliest candidate; "Leave it missing" or "Choose a
   file on the card…" (must be under `User/` or `Elektron/`). Missing files of a project that were in the same folder (a multi-sample's samples, a pack)
   are grouped (front only, `itemsOf` in `RelinkView`): one choice for the group, the folder they are in now (from their
   candidates, the folder holding the most first, "N of M"), "Leave them missing" or "Choose a folder on the card…";
   each file then takes its same-name file in that folder or stays missing; the group unfolds into its rows to change one
   file ("Set file by file" shows once they differ). The Relink button opens a warning modal (undocumented
   format, back up first, card out of the Tonverk, open and save each project on the device after) whose checkbox
   ("I have a backup… I take full responsibility") must be ticked; then `relink_project(dir, changes)` per project
   (`project::relink`), results per project, plan reloaded (the card check runs again by itself). The plan is read again each time the
   tool opens (the card may have changed meanwhile).

7a. **Clean Up** (`CleanUpView`, `stores/cleanup.ts`) — `scan_junk(card, fresh)` (`health::find_junk_in`: the card's
   shared index under `User/` only, the same junk / `.asd` files the check reports) lists them on opening (Refresh walks
   again); `delete_junk(card, paths)` removes
   only files that still qualify as junk / `.asd` and sit under `User/`, after a native confirmation.

7b. **Convert to 48 kHz** (`ConvertView`, `stores/convert.ts`, `convert.rs`; planned on opening) — rewrites in place the WAV files that are not at 48 kHz
   **and that nothing uses** (in the health check's `unused` list: no project, `.elmulti` or preset), so no project,
   preset or multi-sample ever changes (their loop / trim points count samples). Skipped and listed: used files, files
   under a `Wavetables` folder (fixed-length cycles), files hound cannot read. Refused while any project, `.elmulti`
   or preset is unreadable, incomplete, in an unsupported format or has an unflushed log (`blockers`: "unused" cannot be trusted), on a read-only card,
   or without room. `plan_convert_48k(card)` → `ConvertPlan` (candidates, skipped, needed vs available bytes:
   copies + 128 KiB per file + 64 MiB). `start_convert_48k(card)` (thread; `convert-progress` { phase, done, total,
   file } then `convert-done`; `cancel_convert_48k` until the swap starts) runs four phases: convert into
   `<card>/.tontools-48k/new/…` (originals untouched), read every copy back (format, frame count, peak), swap
   (original → `.tontools-48k/originals/…`, copy → original name, two renames), delete the work folder (kept with
   the originals if a swap failed; a later run refuses while it holds originals). Resampling: `rubato`
   `FftFixedInOut`, streamed in blocks, output delay compensated, length = round(frames × 48000 / rate); channels,
   bit depth and format kept, TPDF dither at ≤ 16 bits. Metadata chunks are carried over after the audio
   (`wav::metadata_chunks` / `wav::append_chunks`, every chunk but `fmt `, `data`, `fact` and padding): sample
   positions rescaled to 48 kHz (`smpl` period and loops, `cue ` points, `adtl`/`ltxt` lengths, `bext`
   TimeReference), the rest (`acid`, `inst`, `LIST`/`INFO`, `iXML`…) copied as is. Checked against ffmpeg's soxr:
   −78 dB or better below 18 kHz, differences only above 20 kHz (anti-aliasing cutoff).

8. **Share Projects** (`ShareView`, `stores/share.ts`, `share.rs`; status `experimental`) — a zip of a few projects and the
   files of the card they use, laid out as on the card, for someone to copy to the root of their card (a poor man's
   "collect all and save": projects name their files by card path, so nothing is moved or renamed). `share_plan(card,
   fresh)` → `SharePlan { projects: [ShareProject { dir, name, firmware, active, error, project_bytes, files:
   [ShareFile { path, kind: sample | wavetable | multi_sample, bytes, factory }], missing }] }`, read through the shared
   index and the read cache: the samples and wavetables tables (a multi-sample's slots point into the samples table:
   checked on every real project of a card copy) and each multi-sample's `loaded_from` `.elmulti` / `.eldrum` (its
   samples are in the table already; a source gone is not counted missing, the project holds its mapping); each path
   once, case ignored. `start_share(card, { projects, include_factory }, dest)` (thread; `share-progress` { done, total,
   file } in bytes about every 100 ms, then `share-done`; `cancel_share` between files) reads the projects again from
   the card and writes `User/Projects/<Name>/…` (junk left out), the files at their own paths (`Elektron/` only with
   `include_factory`, off by default, kept in localStorage `tontools.shareFactory`) and a `README.txt` (how to install,
   the factory files left out, the files missing on the sender's card); audio stored, the rest deflated, mtimes kept;
   through `<dest>.tontools-part`, replaced at the end; refused onto the card itself. The view warns about a project
   loaded on the device (its last changes may be only in the working copy: save it on the Tonverk first) and missing
   files; unreadable projects cannot be picked. Writes nothing to the card.

## The shared file index

`file_index.rs`: one walk of a folder (`file_index::build`: every file and folder with its size, mtime and a `junk`
flag, set on OS junk and on everything inside a junk folder), kept in the managed `IndexState` (4 folders at most) and
read by every tool that lists files instead of walking on its own: Samples (`library::list_in`, `usage_in`), Storage
Report (`storage::report`), Kit Generator (`kit::pool_in`), Clean Up (`health::find_junk_in`), Relink's same-name files
(`FileIndex::by_name`). The card is walked as soon as it is known (`index_card(card)`, called by `stores/card.ts`
whenever `root` changes: restored at launch, picked, the only one plugged in), in the background, so the tools find
its index ready. One walk at a time: a tool opening while another walks the same folder waits for it. Every
walk is reported to the whole app as `index-progress` (`IndexProgress { root, done, total, finished }`, `total` = the
count of the folder's last walk, kept after its index is dropped and across launches in
`<app config dir>/index_counts.json` (`{ counts: { <root>: n } }`, `IndexState::use_counts_file` at setup), 0 the
first time a folder is walked), followed by `stores/card.ts`
(`walk`) and drawn by `components/IndexWalkBar.vue`, a strip under the top bar shown after 200 ms ("Reading the card:
n / ~total files and folders", a percent capped at 99, pulsing the first time); the tools' own events (Samples,
Storage, Backup) carry the same estimate; `IndexState::on_walk` (set in `lib.rs`) sends it, whoever started the walk.
The index follows the folder without walking it again:
- a write of Tontools: every write command calls `touched(path)` (slice, Edit's saves, Thin Out, Convert, Clean Up,
  Kit save, project duplicate / rename / relink, preview export, backup destination), which reads that path again at
  once (`patch`: the path and everything under it replaced by what is on disk now, parent folders that appeared added,
  parents kept before children); an index whose folder sits inside the path written is dropped;
- other programs (file manager, a DAW exporting to the card): a `notify` watcher per folder indexed (recursive, started
  before the walk), its events gathered until the folder is quiet 300 ms (2 s at most during a long copy), reads
  (`Access`) ignored, then `patch`ed; when the system lost track (`need_rescan`, an error) the folder is walked again
  whole in the background;
- a card taken out and put back: a thread looks at every folder indexed every 2 s (a card counts as there only while it
  still looks like one, so an empty mount point does not); gone, its index and watcher are dropped; back, it is walked
  again whole (the Tonverk may have changed it), reported like any walk.
An index that changed by itself (a patch, a write of Tontools, a card taken out or put back; not a walk a tool asked
for) is reported as `index-changed` (payload: the folder; `IndexState::on_change`), followed by `stores/card.ts`
(`indexChanged`, with a counter): Samples lists the folder again in place while on screen (`list(false, quiet)`: no
progress, folds and highlight kept, headers of files whose size changed read again), else on its next opening
(`listedFor` cleared); Clean Up scans again while on screen; Storage Report makes its report again while on screen
(`scan(false, quiet)`: report shown and zoom kept, `refreshing`), else on its next opening; Kit Generator's pool is
made again (kits on screen untouched); Relink reads its plan again while on screen and not writing (choices made
kept); Convert plans again while on screen and not converting; Projects lists again, reads the working copy again and
reads the open project again without clearing it; Preview lists its folder's multi-samples again (`isUnder` in
`stores/card.ts`: the folder changed is the one shown or holds it).
A tool's Refresh (or Storage's Scan) still walks again (`fresh`), and Backup always does (it never trusts an earlier
listing and still `stat`s each file on both sides, `backup::scan_in`). Measured on a 17 GB copy of a card (17 k
entries, SSD): one walk 73 ms, each tool reading it 1-60 ms.

**Read cache** (`read_cache.rs`, managed `ReadCache`): what is read from the card's files, kept between tools so a
project is read once: projects (`project::inspect`, nearly all of its time is the RocksDB read), the device's working
copy (`active_project`), `.elmulti` files, presets (`tvpst::references`) and WAV headers (`wav::peek_format`). An
entry is read again when its stamp changes: a project or the working copy by its folder's files (name, size, mtime,
listed on every use), a single file by the size and mtime of its index entry. What depends on the rest of the card
is checked on every use, in the card's index when it is kept (`ReadCache::project(dir, index, …)`,
`project::check_files_with` with `FileIndex::file(rel)`, a lower-case path lookup, case ignored as on exFAT; the disk
only without an index), so a check after a change reads nothing of the card for that: `project::check_files` (run by
`inspect` too) fills each sample's / wavetable's `exists`,
the multi-samples' `source_exists`, `missing_samples` and the user / factory sample counts and bytes. Read through
it: Health Check (`health::check_in(index, cache, progress)`; it lists `User/` from the index, files inside a junk
folder left out), Samples' used flags (`library::usage_in`), Convert's plan (`convert::plan_in`; the run itself still
plans again from a fresh walk and fresh reads), Relink's plan (`relink::plan_in`), the Project Inspector
(`inspect_project`, `active_project`). Writes never trust it: `project::relink` / `rename` check the working copy
themselves. The Health Check also looks up the `.elmulti` slots and preset references in the index (the disk only
for a path holding `..`). Everything kept is saved for the next launch in `<app cache dir>/projects.json`
(`ReadCache::use_file` at setup, `save` after each card check and project opened, only when something was read;
through a `.tontools-part` name; `{ version, projects, active, elmultis, presets, wavs }`, ignored when written by
another version of Tontools; each entry still checked against its stamp), and after each card check what the card no
longer holds is forgotten (`prune`: entries under the card whose path the index lacks, `.system/` kept). Preview's
`list_elmultis` reads the index and the cache when the folder sits in a kept index (its own walk otherwise).
Measured on the same copy: Health Check 540 ms with nothing kept, 49 ms once kept; Samples' used flags and Convert's
plan 44 ms, Relink 13 ms; at the next launch, a first check 20 ms instead of 330-370 ms (file 4.8 MB, read in 10 ms).

## Conventions

- **Card paths: always the card root** (the folder holding `Elektron/` and `User/`), never `User/`: the device
  stores its paths relative to it (`User/…`, `Elektron/…`, `/mnt/sdcard/…`), and the factory library and
  `.system/active_project` sit outside `User/`. Every card command takes the root and goes through
  `backup::card_root(path)`, which also accepts the card's `User` folder and resolves it to the root (paths saved by
  older versions, e.g. `backup.json`, keep working). `SdCard { root, label }`; the front gets the normalized root
  back from `validate_card`.
- **Read-only volumes**: `backup::is_read_only(path)` reads the mount table through `sysinfo` (`ST_RDONLY` on
  Linux/macOS, `FILE_READ_ONLY_VOLUME` on Windows: a locked SD card, NTFS mounted read-only…). Every write to the card
  or a backup folder calls `require_writable` first (`delete_junk`, `duplicate_project`, `rename_project`, backup
  `run` on its destination), and the front shows it up front (`card.readOnly`, `project.readOnly`, `is_read_only`
  command) with the write buttons disabled.

- Note names: 60 = C4, sharps written `#` (`C#4`), used as-is in file names.
- Velocity layer threshold: 0.0 for the first layer, else `(prev_vel + cur_vel) / 2 / 127`
  rounded to 7 decimals. For 8/16/24: `0.0`, `0.0944882`, `0.1574803`.
- **Commands never block the window**: a plain `fn` Tauri command runs on the main thread, which also paints the
  UI. Anything that reads the disk is an `async` command wrapping its work in `blocking(…)` (`commands.rs`,
  `spawn_blocking`); long jobs run in a thread and emit progress events. The live keyboard's commands (`live_note`, `live_all_off`,
  `live_playheads`) are `async` too, though instant: a note must never wait while the window paints. The Project Inspector shows its screen
  at once, lists the projects, then reads the device's working copy (`active_project`) and the opened project
  (`inspect_project`) with a progress bar (`project-progress` { phase, done, total } in bytes of SST files, one event
  per percent).
- Rust `Serialize/Deserialize` structs are the source of truth, mirrored in TS in `src/types.ts`.
  App enums are `snake_case` (`ok`, `silence`…); `.elmulti` keys are `kebab-case`.
- Sample paths inside the `.elmulti` are relative to its folder (bare file name).
- UI: Tailwind v4 (`@tailwindcss/vite`), one font (system stack), no component library. `src/style.css` holds
  the theme tokens (`--bg`, `--bg-2`, `--bg-3`, `--line`, `--fg`, `--fg-dim`, `--accent`, `--on-accent`, `--warn`,
  `--bad`), exposed to Tailwind through `@theme inline` as `bg-bg-2`, `text-fg-dim`, `border-line`, `text-accent`…
  (the default palette is dropped: only these tokens exist). Dark is the default; light follows the OS
  (`prefers-color-scheme`) unless `data-theme="dark"|"light"` is set on `<html>` (`src/theme.ts`, toggle in the
  top bar, stored in `localStorage`, applied by an inline script in `index.html` before the first paint). Never
  hard-code a colour in a view: use a token so both themes work. A small `@layer components` in `style.css`
  names the recurring blocks: `panel`, `msg` + `msg-ok|msg-err|msg-warn`, `stat` + `stat-value|stat-label`,
  `field` (+ `unit`), `list-box`, `progress > .bar`, `table` (+ `num`), `primary` (accent button; a `text-fg-dim`
  inside it turns to `--on-accent` at 75 %, a rule outside the layers), `icon`.
  Everything else is utilities in the templates; views have no `<style>` block.
- Icons: Lucide (`lucide-vue-next`), imported by name where used. Every tool has an `icon` component in
  `src/tools.ts` (Home card + top bar). In a button, an icon goes first with `class="icon"` (buttons are
  `inline-flex`); list-style buttons (card pickers, project lists) take `justify-start text-left`.

## `.elmulti` format (TOML, exact)

```toml
# ELEKTRON MULTI-SAMPLE MAPPING FORMAT
version = 0
name = 'Nom'

[[key-zones]]
pitch = 60
key-center = 60.0

[[key-zones.velocity-layers]]
velocity = 0.0944882
strategy = 'Forward'

[[key-zones.velocity-layers.sample-slots]]
sample = 'fichier.wav'
loop-mode = 'Off'
```

`velocity` = lower bound of the layer (0..1). Key zones ascend by pitch; Tontools writes layers ascending by velocity,
but files on the card may list them loudest first (and the softest may start above 0): everything reads them by
threshold, never by position (`KeyZone::layers_by_velocity` for Thin Out and Normalize, `order` / `atRank` /
`layerRank` in `stores/edit.ts` for Edit's grid rows, keyboard velocity, ↑ ↓, threshold handles and tuning check;
the file keeps its order on save).
Optional sample-slot fields: `loop-mode` (`'Forward'`|`'Off'`), `loop-start`, `loop-end`, `loop-crossfade`
(integers, in samples), `keep-looping-on-release` (bool), `trim-start`, `trim-end`.
Implementation: `src-tauri/src/elmulti.rs` — serde structs + `toml` to read, `toml_edit` to write
(arrays of tables `[[…]]`, single-quoted strings, header comment). No string concatenation.
The test `writes_the_reference_example_byte_for_byte` locks the exact output.

## Plan JSON

`Plan { params, pitches, velocities, slots[], sample_count, total_secs, size_gb }`,
`Slot { index, pitch, note_name, velocity, start, note_len, release }`.
It is the map between the MIDI and the render: Slice uses `start`/`note_len`/`release` to locate
each note in the WAV, `velocities` for the thresholds. Keep it next to its render.

## Layout

```
src-tauri/src/
  lib.rs         command registration + managed state (audio Player)
  file_index.rs  the shared walk of the card (or any folder) every listing tool reads
  read_cache.rs  projects, working copy, .elmulti, presets and WAV headers read once, read again when their files change
  commands.rs    Tauri commands (typed payloads)
  plan.rs        PlanParams / Plan / Slot, build_plan
  presets.rs     built-in + user plan presets, last params
  midi.rs        plan → SMF (midly)
  generate.rs    writes .mid + plan.json, reads plan.json
  jobs.rs        multi-samples made with Tontools, in progress and history (MIDI + plan kept in the app data dir)
  wav.rs         WAV read/write (hound), 48 kHz check
  slice.rs       slicing + .elmulti construction
  sampler.rs     offline multi-sample renderer (preview)
  templates.rs   preview note sequences
  thin.rs        Thin Out: lighter multi-sample from an existing .elmulti
  normalize.rs   Normalize: a multi-sample's peaks brought to a target, per velocity layer or whole
  tvpst.rs       Tonverk presets: files a .tvpst references, the multi-sample it plays
  elmulti.rs     Elektron format
  audio.rs       sample playback (rodio), stream opened per playback
  backup.rs      SD card detection + mirror backup
  storage.rs     storage report (size tree, categories, largest files)
  sst.rs         read-only RocksDB SST reader (snap)
  wal.rs         RocksDB log format: MANIFEST and write-ahead log (read, append a batch), CRC32C
  project.rs     Tonverk project decoding (samples, multi-samples)
  health.rs      card health check + unused audio + junk deletion
  convert.rs     48 kHz conversion of unused WAV files (rubato)
  render_watch.rs the render of a job in the DAW's export folder
  relink.rs      Relink Missing Files: missing samples of every project with same-name files
  share.rs       Share Projects: a zip of projects and the files they use, laid out as on the card
  library.rs     Samples: every audio file of the card, headers, used flags, audition
  decode.rs      WAV / AIFF / FLAC decoding for auditioning (symphonia)
  loop_hint.rs   loop or one-shot: acid / smpl / INST chunks, then the name
  kit.rs         Kit Generator: one-shot pool and roles, kit decoding, .eldrum writing
  keyboard.rs    the desktop's keyboard layout (KDE / GNOME settings), for the key labels
  record.rs      Record Test: a note played on a MIDI output while an audio input is recorded
  live.rs        live playing from the computer keyboard or a MIDI keyboard (note on / off, voices)
  midi_in.rs     MIDI input device (midir): note messages to the live instrument
  preset_setup.rs a preset's setup in readable form (sections, raw parameters)
  loop_finder.rs Find Loop: sustain loop of a sample slot (held part, zero crossings, waveform match)
  tuning.rs      Edit: the pitch a sample slot really plays at (YIN-style, within half an octave of the key center), its level
  slot_audio.rs  Edit: decoded slots cache, waveform of a stretch, zero-crossing snap, the edited multi-sample as a live instrument
  notes.rs       note names
src/
  api.ts         invoke/listen wrappers
  types.ts       TS mirrors
  nav.ts         current screen (Home or a tool), openTool / goHome
  stores/        card.ts (the app's SD card), editLibrary.ts (Edit's list of multi-samples), normalize.ts, midi.ts (MIDI input), recordTest.ts, cleanup.ts, convert.ts, relink.ts, share.ts, samples.ts, kits.ts, multisample.ts, generate.ts, slice.ts, edit.ts, backup.ts, storage.ts, project.ts, health.ts, preview.ts, thin.ts (Pinia)
  tools.ts       tool registry (Home cards + tabs)
  views/         HomeView, MultisampleView, EditView, BackupView, StorageView, ProjectView, HealthView, SamplesView, KitView, RecordTestView, CleanUpView, ConvertView, RelinkView, ShareView, PreviewView
  components/    IndexWalkBar (the shared index's walk, under the top bar), KeyMap (each key's key zone and transposition, Edit), AmpEnvelope (an AMP-page envelope drawn and dragged, Edit), LiveKeyboard (piano on the computer keyboard, Edit), LoopWaveform (a slot's loop on its waveform), LoopSearchOptions (Match the timbre + Shortest loop, Edit), MidiPicker, DragFile (a file dragged out of the window into another app), DropZone, SlotGrid, VelocityBar, SampleEditor, ExportFolder, SaveElmultiDialog (Edit's Save: new .elmulti or overwrite), NormalizeDialog / ThinDialog / FindLoopsDialog (Edit's Normalize…, Save a lighter copy… and Find loops…), AboutDialog, Treemap, StorageTree, CardPicker, NoCard, SdCardIcon, NoteInput, KeyRangePiano, VelocityChart, TimingChart, SearchField (magnifier + clear button, Esc clears with `clear-on-esc`), InfoHint (ⓘ with a hover bubble: the webview does not reliably show native `title` tooltips; `align="end"` near the right edge)
```

## Required tests (cargo)

- default plan: 480 slots, 96.2 min
- drive: positive packs the layers near the top, negative near the bottom, out of range refused; an older `curve` read back (`tight_high` = drive 50, same velocities as the old square root)
- jobs: a job written with its MIDI (named after the multi-sample) and plan, listed, refused without a name, deleted only by id,
  kept as history once sliced (outcome recorded, `.elmulti` presence checked)
- render_watch: the newest finished render long enough found in the export folder (older than the job, too short,
  still being written and non-WAV files left out, another rate still found, a missing folder an error; every WAV
  listed newest first with its verdict (render, older render, before the job, writing, too short, unreadable))
- velocity thresholds 0.0 / 0.0944882 / 0.1574803
- `.elmulti` read/write round trip on the example above (byte-identical output); saved in place through a temp file or as a new file next to it (taken name, empty name, path refused)
- end-to-end slice on a synthetic WAV, refusal of a non-48 kHz file
- backup: card saved in `card.json`, taken from an older `backup.json` source, dropped when gone; mirror then skip unchanged, scan progress phases, extras kept unless `delete_extras`, cancel between files, refuse nested folders, only a card (root or its `User` folder) as source, a whole backup of a project that lost files on the card left untouched, whole card mirrored (`User/`, `Elektron/`, `.system/`, OS root folders skipped)
- storage: categories by extension / `Projects/`, size tree with descending children, totals and largest files, junk skipped,
  built from the shared index
- file_index: every entry with its size, junk flagged (inside a junk folder too), parents before children, same-name
  files case-insensitively without junk, a file looked up by path (case and separator ignored, a folder is not a file); an index kept until a fresh walk or a write under its folder (a write elsewhere keeps it), the last count saved for the
  next launch
- file_index (follow): changed paths read again in place (gone, new folder with its parents, junk, nested paths once,
  the same entries as a new walk), changes made by another program applied by the watcher and reported, a card taken out loses its
  index and is walked again once back
- read_cache: a file read again only when its stamp changes; a project's database not read again while its folder is
  unchanged but a sample put back found, a new file in its folder read again; a project kept for the next launch (not
  read again, the index giving the same answers as the card), read again once pruned
- project: synthetic SST written by the test helper `project::tests::write_sst`; samples and mappings decoded, deleted key dropped, missing file flagged, warning on an unreadable log, last changes read from the log and only the live tables read (obsolete SST ignored, MANIFEST naming a missing file not trusted, incomplete database reported), relink through a write-ahead log (`ProjectV15` sample, `ProjectV19` sample and
  wavetable; next file and sequence numbers, two repairs in a row, tables untouched; refused for a missing file, a path
  off the card, an unknown id, a `ProjectV15` wavetable, the active project, an incomplete database, nothing written), refusal of non-project folders, duplicate next to the original (work folder outside `Projects/`, old `.tontools-part` leftovers removed), pool slots, rename refused for the active project read from a synthetic `.system/active_project`, a `ProjectV19` project (packed samples, wavetables, multi-samples decoded whole with an empty drum pad, firmware from the tag), a real packed multi-sample decoded and a broken one falling back to its tail, unknown format reported; tracks that play each sound (Multi Player, Subtracks, Single Player with no machine set, Wavefinder oscillators, Grainer,
  Stretcher, Waveswarmer, MIDI playing nothing; stale parameter of another machine, track 9, non-machine node and unknown number ignored), sounds a `ProjectV19` project no longer holds (grouped, 0 and other machines left out, none for `ProjectV15`), pattern names A01…H16
- preview: templates stay inside the range and sorted, zone/layer selection, transposition measured on a sine, missing slot file reported, slot with a stray data byte loaded, loop sustains past the sample end, limiter
- thin: levels follow the built-in ladder, nearest-zone picking (step 12 and 3 on a step-2 source), layer grouping
  (20→4 = thresholds 0/5/10/15, samples 2/7/12/17), end-to-end on a synthetic folder (only kept samples copied and
  renamed, existing / nested destination refused, missing sample refused)
- normalize: per layer keeps the notes of a layer apart (gain = target − the layer's loudest peak), whole one gain;
  a file shared by two layers takes the smaller gain, tiny gains skipped; a new multi-sample (renamed, format kept,
  source untouched, existing / nested destination refused) or in place (nothing left to change after); 16-bit and
  float files keep their format and metadata; a missing file blocks the run
- loop_hint: name then folders, loop words beat one-shot words beat instruments, tempos, no false hit on notes /
  velocities or words inside words; acid (after an odd-sized data chunk), smpl and AIFF INST read
- samples: User + factory listed without junk, any other folder listed whole relative to it, headers read and paths off the card refused, used by .elmulti and factory
  preset, envelope of a loaded sample, presets listed and read as their multi-sample; tvpst: Multi Player / Subtracks / Single Player
  presets as a multi-sample with card-relative paths, Grainer / Wavefinder / Waveswarmer / Stretcher / MIDI / empty / off-card presets refused; preset_setup: Multi Player sections (values, active
  rules, FX named, controllers, arp steps, raw groups in file order), Subtracks pads with their samples, Wavefinder oscillators, Grainer sections; live: note held then
  released to silence, nearest zone and all-off, voice cap and mix within full scale, six-note chord limited without
  flattening the wave, device rate and channels, voices publish their playhead (zone, layer, frame at the note's speed, released), a drum kit plays only on its pads' notes, the sustain pedal holds released notes until it comes up (all off releases them), a MIDI note's level set by the velocity curve, a swapped instrument plays the next
  notes while the old ones ring, a held note takes a loop moved under it (a replaced sample does not), an envelope shapes the notes (attack, sustain changed under a held note, release); kit: roles from name then folders (glued words, prefixes, open hats), loops / multi-sample
  slots / long files / wavetables left out of the pool, pool per folder, a kit decoded with an empty pad and a missing file,
  `.eldrum` saved with its copied samples (header, pitches, `''` pad), existing name and empty kit refused; keyboard: first KDE layout (variant, `Use=false`) and GNOME source read; midi_in: note on / off on every
  channel, velocity 0 = off, CC 64 (sustain), CC 120 / 123, other messages ignored, a device recognised when its ALSA numbers change; decode: WAV header and samples, peaks over both channels, 60 Hz / 800 Hz / 10 kHz sines land in the low / mid / high band
- tuning: detuned notes measured to the cent (C1 to C5, sharp and flat), trims respected, noise / silence / too short refused; level of the sounding part without silences (6 dB softer reads 6 dB lower)
- loop_finder: a swell in the middle does not shorten the held part, the shortest loop kept (the longest the held part allows when it asks for more); with timbre, a pad going dark → bright → dark gets a loop whose ends sound alike (without, they differ) and one that keeps brightening a long crossfade, fit_loop scoring the timbre too; a loop carried over to a softer layer lands back on its zero crossings (good, crossfade kept, too short
  refused); a held tone gets a good loop inside its held part with no click when played through `SlotPlayer`, loop and
  crossfade inside the trims, noise a poor loop with a crossfade, a drum hit / a fading piano-like note / silence / a
  too short sample none; sampler: the loop point rendered around the wrap (start 2 s before the end or the loop start, wrap, silence after), a held note on one slot lasts as long as its loop allows (and through an envelope: delay, attack, sustain, its release); slot_audio: peaks of a
  stretch (one column per frame zoomed in, clamped), snap onto the nearest rising zero crossing (unchanged out of
  reach), the multi-sample on screen built into an instrument (missing file, one decode per file, progress per file, size cap counting only new files and refusing from the headers before decoding)
- record: MIDI note on / off / all off on the chosen channel, noise floor, onset delay and peak per note measured on a
  synthetic recording, a noisy input raising the threshold, a silent note found silent, settings checked
- convert: pitch, length, level and layout kept (16-bit, 24-bit, float; 44.1 and 96 kHz), truncated copy caught, only unused
  files planned (used and wavetable skipped), in place through the work folder, cancel leaves the card untouched,
  unreadable reference blocks the run, interrupted work folder refused, metadata chunks carried over in order with
  smpl / cue / ltxt positions rescaled and acid / INFO copied as is
- share: a project's files planned (samples, factory flagged, multi-sample source, missing, active project); the zip as on the
  card (project folder without junk, files at their paths, README listing factory and missing files), factory files
  only when asked, an existing zip replaced; no project / unknown / `..` / onto the card refused, nothing left on cancel;
  zip dates
- health: synthetic card with every issue kind (presets included, a missing sample no track plays, an old-format
  project, a folder in `Projects/` that is not a project, an incomplete project with and without the device's working copy, a sound a `ProjectV19` project no longer holds), same-name files
  found for a moved sample and a moved multi-sample source and their ranking, a `ProjectV19` project's missing wavetable (with the track playing it) and used files, an unknown project format reported and blocking Convert to 48 kHz, Clean Up finds the same junk as the check, unused list order, junk deletion limited to junk under `User/`, odd-chunk WAV header

## Windows, macOS and Linux builds

No Windows or macOS build locally: `.github/workflows/build.yml` runs tests on Ubuntu, then builds the Windows
installers (`.exe` NSIS, `.msi`) on `windows-latest`, a universal macOS `.dmg` (Apple Silicon + Intel, target
`universal-apple-darwin`) on `macos-latest` and the Linux packages (`.AppImage`, `.deb`, `.rpm`) on `ubuntu-22.04`
(the oldest runner, so the binary's glibc runs on more distributions) via `tauri-apps/tauri-action`. A push to `main` or a pull
request only runs the tests; the installers are built for a `v*` tag, which also attaches them to a draft GitHub release,
or a manual run (`workflow_dispatch`, all / windows / macos / linux), both uploading them as the `tontools-windows`,
`tontools-macos` and `tontools-linux` artifacts. Release: bump the version in `package.json`, `src-tauri/tauri.conf.json` and
`src-tauri/Cargo.toml`, push the tag `vX.Y.Z`, then publish the draft. The `.dmg` is signed and notarized only when the `APPLE_*` secrets are set (certificate, signing identity,
Apple ID, app-specific password, team ID); otherwise Gatekeeper needs right-click > Open on first launch.
