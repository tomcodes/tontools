# Tontools

Desktop app (Rust + Tauri 2 + Vue 3 / TypeScript / Vite / Pinia) that builds multi-sample
instruments for the Elektron Tonverk from a VST rendered in Ableton Live.
No Python. All audio and file processing is Rust (`src-tauri/`); Vue (`src/`) is UI only.

**Language: everything is in English** (UI text, error messages, comments, docs), using the Tonverk's
own vocabulary: multi-sample, key zone, key center, velocity layer, sample slot, loop mode / loop start /
loop end / loop crossfade / keep looping on release, trim start / trim end.

## Commands

```
pnpm install        # once (pnpm only, never npm)
pnpm tauri dev      # dev app (Vite on :1420)
pnpm typecheck      # vue-tsc
cd src-tauri && cargo test
pnpm tauri build    # native binary + packages in src-tauri/target/release/bundle/
```

## Home and the tool registry

The app opens on a **Home** screen listing every tool as a card, grouped, with `planned` ones greyed out
("Coming soon"). Both Home and the tab bar are built from `src/tools.ts` (`TOOLS`): to add a feature, add an
entry there and a view branch in `App.vue`. The brand in the tab bar goes back to Home.

## The three screens

1. **Generate** — writes `<base>.mid` + `<base>_plan.json`.
   Params: low/high key (MIDI 0-127), step in semitones, velocity layers, curve
   (`linear` or `tight_high` = denser near the top, exponent 0.5), velocity min/max, note length,
   release, guard, pre-roll (s), BPM. Defaults: 21-108, step 3, 16 layers, linear 8→127,
   note 10 s, release 1.5 s, guard 0.5 s, pre-roll 1 s, 120 BPM → **480 slots, 96.2 min**.
   Timeline: `slot_len = note + release + guard`, `start_i = pre_roll + i × slot_len`,
   `total = pre_roll + n × slot_len + (note + release)` (final tail margin).
   Slot order: ascending pitch, then ascending velocity. One MIDI marker (meta Marker) per key.
   MIDI: format 0, PPQ 480, tempo = plan BPM. **The Live set must run at the same BPM.**
   Live ignores the MIDI end-of-track and sizes the clip to the last note-off rounded up to the bar
   (5760 s with defaults), so a render is normally shorter than `total_secs`. Slice only errors when the
   render ends before the last note-off, and warns when it ends before the last release. The user should
   set the export selection to at least `total_secs` to keep the last tail intact.
   Size estimate: stereo 48 kHz 24-bit, GB = 1e9 bytes.
   Presets: six built-in detail levels XLite → XHigh (compiled in `presets.rs`, read-only; Medium = defaults) + user presets in `<app config dir>/presets.json`
   (`{ presets: [{ name, params }] }`). The last params used are saved to `last_params.json` in the same
   folder (debounced) and restored at startup. Saving under a built-in name is refused.
2. **Slice** — drop the rendered WAV (one track exported from the start to the end of the MIDI clip,
   **48 kHz required**, anything else is refused with a message) + a plan.json + a multi-sample name.
   Per slot: window `[start − 0.05, start + note + release + 0.3]` (bounded by the next slot's start),
   attack = first sample > −60 dBFS keeping 5 ms before, end = last sample > −84 dBFS + 50 ms,
   30 ms linear fade-out. Output WAV 24-bit, source channels/rate. Clipped = peak ≥ 0.999.
   Slicing runs in a thread (`start_slice`) and emits `slice-progress` (SlotResult) then `slice-done`.
   Statuses: `ok`, `silence`, `clipped`, `error`. Clicking a cell auditions the sample (rodio, dedicated audio thread).
   Output: `<Name>/<Name>_<NoteName>_v<vel:03>.wav` + `<Name>/<Name>.elmulti`. The name is sanitized (spaces → `_`).
3. **Edit** — opens a `.elmulti`, renames it, moves velocity layer thresholds (0-127 bar, one handle per layer,
   applied by default to every key zone with the same layer count), edits loop points per sample slot,
   saves. "Find Loop" button is disabled: stub in `src-tauri/src/loop_finder.rs` (future rustfft).

## Conventions

- Note names: 60 = C4, sharps written `#` (`C#4`), used as-is in file names.
- Velocity layer threshold: 0.0 for the first layer, else `(prev_vel + cur_vel) / 2 / 127`
  rounded to 7 decimals. For 8/16/24: `0.0`, `0.0944882`, `0.1574803`.
- Rust `Serialize/Deserialize` structs are the source of truth, mirrored in TS in `src/types.ts`.
  App enums are `snake_case` (`linear`, `tight_high`, `ok`…); `.elmulti` keys are `kebab-case`.
- Sample paths inside the `.elmulti` are relative to its folder (bare file name).
- UI: dark, one font (system stack), no UI framework. Global CSS in `src/style.css`.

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

`velocity` = lower bound of the layer (0..1). Key zones ascend by pitch, layers ascend by velocity.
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
  commands.rs    Tauri commands (typed payloads)
  plan.rs        PlanParams / Plan / Slot, build_plan
  presets.rs     built-in + user plan presets, last params
  midi.rs        plan → SMF (midly)
  generate.rs    writes .mid + plan.json
  wav.rs         WAV read/write (hound), 48 kHz check
  slice.rs       slicing + .elmulti construction
  elmulti.rs     Elektron format
  audio.rs       sample playback (rodio)
  loop_finder.rs stub
  notes.rs       note names
src/
  api.ts         invoke/listen wrappers
  types.ts       TS mirrors
  stores/        generate.ts, slice.ts, edit.ts (Pinia)
  tools.ts       tool registry (Home cards + tabs)
  views/         HomeView, GenerateView, SliceView, EditView
  components/    DropZone, SlotGrid, VelocityBar, SampleEditor
```

## Required tests (cargo)

- default plan: 480 slots, 96.2 min
- velocity thresholds 0.0 / 0.0944882 / 0.1574803
- `.elmulti` read/write round trip on the example above (byte-identical output)
- end-to-end slice on a synthetic WAV, refusal of a non-48 kHz file

## Windows builds

No Windows build locally: `.github/workflows/build.yml` runs tests on Ubuntu, then builds the Windows
installers (`.exe` NSIS, `.msi`) on `windows-latest` via `tauri-apps/tauri-action`. Every push to `main`
uploads them as the `tontools-windows` artifact; a `v*` tag also attaches them to a draft GitHub release.
