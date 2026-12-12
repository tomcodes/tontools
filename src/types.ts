// Mirrors of the Rust structs in src-tauri/src (serde JSON).

export interface PlanParams {
  low_note: number;
  high_note: number;
  step: number;
  layers: number;
  /** Bends the velocity curve (as Live's Velocity device): -100..100, 0 = evenly spaced, positive = layers packed
   * near the top. */
  drive: number;
  vel_min: number;
  vel_max: number;
  note_len: number;
  release: number;
  guard: number;
  pre_roll: number;
  bpm: number;
}

export interface Preset {
  name: string;
  params: PlanParams;
  /** Compiled-in preset: cannot be overwritten or deleted. */
  builtin: boolean;
}

export interface Slot {
  index: number;
  pitch: number;
  note_name: string;
  velocity: number;
  start: number;
  note_len: number;
  release: number;
}

export interface Plan {
  params: PlanParams;
  pitches: number[];
  velocities: number[];
  slots: Slot[];
  sample_count: number;
  total_secs: number;
  size_gb: number;
}

/** A multi-sample made with Tontools (`jobs.rs`): its MIDI file and plan, kept by Tontools. */
export interface Job {
  id: string;
  name: string;
  /** Seconds since the Unix epoch. */
  created: number;
  midi_path: string;
  plan: Plan;
  /** Set once sliced: the job is history. */
  sliced: Sliced | null;
  /** The sliced .elmulti is still where it was written. */
  elmulti_exists: boolean;
}

export interface Sliced {
  /** Seconds since the Unix epoch. */
  at: number;
  elmulti_path: string;
  ok: number;
  silence: number;
  clipped: number;
  errors: number;
}

export interface GeneratedFiles {
  midi_path: string;
  plan_path: string;
  plan: Plan;
}

/** A render found in the DAW's export folder (render_watch.rs). */
export interface FoundRender {
  path: string;
  /** Seconds since the Unix epoch. */
  modified: number;
  duration_secs: number;
  sample_rate: number;
}

/** Why a WAV of the export folder is, or is not, a job's render (render_watch.rs `Verdict`). */
export type RenderVerdict = "render" | "older_render" | "before_job" | "writing" | "too_short" | "unreadable";

/** A WAV of the DAW's export folder (render_watch.rs `RenderCandidate`). */
export interface RenderCandidate {
  path: string;
  /** Seconds since the Unix epoch. */
  modified: number;
  duration_secs: number | null;
  sample_rate: number | null;
  verdict: RenderVerdict;
}

export interface WavInfo {
  path: string;
  sample_rate: number;
  channels: number;
  bits_per_sample: number;
  frames: number;
  duration_secs: number;
}

export type SlotStatus = "pending" | "ok" | "silence" | "clipped" | "error";

export interface SlotResult {
  index: number;
  pitch: number;
  velocity: number;
  status: SlotStatus;
  file: string | null;
  frames: number;
  peak_db: number;
  message: string | null;
}

export interface SliceSummary {
  out_dir: string;
  elmulti_path: string;
  ok: number;
  silence: number;
  clipped: number;
  errors: number;
  /** Smallest and largest gain the Normalize option applied (dB), when it was on. */
  normalize_gain_db?: [number, number] | null;
  /** Why the Normalize option failed (the samples are then as sliced). */
  normalize_error?: string | null;
}

export type SliceDone = ({ kind: "finished" } & SliceSummary) | { kind: "failed"; message: string };

// .elmulti (TOML) — kebab-case keys as in the file.
export type LoopMode = "Forward" | "Off";

export interface SampleSlot {
  sample: string;
  "loop-mode"?: LoopMode;
  "loop-start"?: number;
  "loop-end"?: number;
  "loop-crossfade"?: number;
  "keep-looping-on-release"?: boolean;
  "trim-start"?: number;
  "trim-end"?: number;
}

export interface VelocityLayer {
  velocity: number;
  strategy: string;
  "sample-slots": SampleSlot[];
}

export interface KeyZone {
  pitch: number;
  "key-center": number;
  "velocity-layers": VelocityLayer[];
}

export interface ElMulti {
  version: number;
  name: string;
  "key-zones": KeyZone[];
}

export interface LoadedElMulti {
  path: string;
  dir: string;
  multi: ElMulti;
}

// SD card backup (src-tauri/src/backup.rs)
export interface SdCard {
  root: string;
  label: string;
}

export interface FileEntry {
  rel: string;
  size: number;
  /** A file to copy that replaces an older copy in the backup (false: new in the backup). */
  modified: boolean;
}

export interface BackupScan {
  to_copy: FileEntry[];
  unchanged_files: number;
  unchanged_bytes: number;
  to_copy_bytes: number;
  /** Files only in the backup; deleted only when the user confirms it. */
  extra: FileEntry[];
  extra_bytes: number;
  /** Databases on the card that lost files (switched off while saving): their copy in the backup is
   * neither replaced nor deleted. */
  damaged: DamagedDatabase[];
}

export interface DamagedDatabase {
  /** Relative to the card root. */
  rel: string;
  /** "MANIFEST-000058 is missing". */
  reason: string;
  /** The backup holds this folder, left untouched. */
  kept: boolean;
  /** That folder is a whole database. */
  backup_whole: boolean;
}

/** Backup scan (`backup-scan-progress`): "Finding files on the card" (total 0, unknown yet),
 * "Comparing with the backup", "Looking for files gone from the card" (total 0); the front adds
 * "Preparing the list". */
export interface ScanProgress {
  phase: string;
  done: number;
  total: number;
}

export interface BackupProgress {
  done_files: number;
  total_files: number;
  done_bytes: number;
  total_bytes: number;
  current: string;
}

export interface BackupSummary {
  source: string;
  dest: string;
  copied_files: number;
  copied_bytes: number;
  unchanged_files: number;
  extra_files: number;
  deleted_files: number;
  cancelled: boolean;
  errors: string[];
}

export type BackupDone = ({ kind: "finished" } & BackupSummary) | { kind: "failed"; message: string };

export interface BackupSettings {
  dest: string | null;
}

// ---- Storage report (src-tauri/src/storage.rs) ----

export type FileCategory = "sample" | "multi_sample" | "project" | "midi" | "other";

export interface StorageNode {
  name: string;
  /** Relative to the scanned root; empty for the root. */
  rel: string;
  size: number;
  is_dir: boolean;
  category: FileCategory | null;
  children: StorageNode[];
}

export interface CategoryTotal {
  category: FileCategory;
  bytes: number;
  files: number;
}

export interface LargestFile {
  rel: string;
  size: number;
  category: FileCategory;
}

/** Listing of the Samples tool (`samples-progress`): "Finding files" (total 0, unknown yet), then
 * "Reading sizes". */
export interface ListProgress {
  phase: string;
  done: number;
  total: number;
}

/** A walk of a folder for the shared file index (`index-progress`), whichever tool asked for it. */
export interface IndexProgress {
  root: string;
  /** Entries found so far. */
  done: number;
  /** Entries the last walk of this folder found (at least `done`): an estimate; 0 the first time. */
  total: number;
  /** The walk is over. */
  finished: boolean;
}

export interface StorageProgress {
  /** "Finding files" (total = estimate from the last walk, 0 the first time) then "Preparing the display". */
  phase: string;
  done: number;
  total: number;
}

export type StorageDone = ({ kind: "finished" } & StorageReport) | { kind: "failed"; message: string };

export interface StorageReport {
  root: string;
  tree: StorageNode;
  total_bytes: number;
  file_count: number;
  dir_count: number;
  by_category: CategoryTotal[];
  largest: LargestFile[];
}

// ---- Project inspector (src-tauri/src/project.rs) ----

export interface ProjectSample {
  id: number;
  /** Relative to the card root (`User/...` or `Elektron/...`). */
  path: string;
  /** null when the project is not on a card layout. */
  exists: boolean | null;
  slot_uses: number;
  /** Slot in the project's pool as the device shows it: "038", "W021". null for a sample an instrument brought. */
  pool_slot: string | null;
  /** The patterns and tracks that play it, directly or through a multi-sample or drum set. */
  uses: SoundUse[];
}

/** One track of one pattern that plays a sound, read from the pattern's kit. */
export interface SoundUse {
  /** "A01" … "H16". */
  pattern: string;
  /** Audio track, 1-8. */
  track: number;
  machine: "Single Player" | "Multi Player" | "Subtracks" | "Grainer" | "Stretcher" | "Wavefinder" | "Waveswarmer";
  /** Subtrack holding the sample (1-8). */
  subtrack: number | null;
  /** Wavefinder oscillator, 1 or 2. */
  oscillator: number | null;
}

export interface ProjectSampleSlot {
  sample_id: number | null;
  loop_mode: string | null;
  loop_start: number | null;
  loop_end: number | null;
  loop_crossfade: number | null;
  keep_looping_on_release: boolean | null;
  trim_start: number | null;
  trim_end: number | null;
}

export interface ProjectVelocityLayer {
  nominal_velocity: number;
  strategy: string | null;
  sample_slots: ProjectSampleSlot[];
}

export interface ProjectKeyZone {
  pitch: number;
  key_center: number;
  velocity_layers: ProjectVelocityLayer[];
}

export interface ProjectMapping {
  id: number;
  name: string;
  /** Source .elmulti / .eldrum relative to the card root, when recorded. */
  loaded_from: string | null;
  source_exists: boolean | null;
  key_zones: ProjectKeyZone[];
  slot_count: number;
  sample_ids: number[];
  /** The patterns and tracks that play it. */
  uses: SoundUse[];
}

/** A sound the tracks play by a number the project's table no longer holds (firmware 1.5.0 projects). */
export interface UnknownSound {
  table: "sample" | "wavetable" | "multi-sample";
  id: number;
  /** "sample 057", "wavetable W003", "multi-sample #2". */
  label: string;
  uses: SoundUse[];
}

export interface ProjectInfo {
  dir: string;
  name: string;
  version_tag: string;
  card_root: string | null;
  samples: ProjectSample[];
  /** Wavetables the project uses (firmware 1.5.0 projects); `slot_uses` is 0. */
  wavetables: ProjectSample[];
  mappings: ProjectMapping[];
  /** Samples and wavetables not found on the card. */
  missing_samples: number;
  unknown_sounds: UnknownSound[];
  /** The project's format is one Tontools knows. */
  format_supported: boolean;
  /** Firmware that saved it, from the format tag: "before 1.5.0", "1.5.0 or later"; null if unknown. */
  firmware: string | null;
  /** Key zones, layers and slots of the multi-samples were read (false when one could not be decoded). */
  mappings_decoded: boolean;
  warnings: string[];
  /** Unix seconds, from the project folder's files. */
  created: number | null;
  last_saved: number | null;
  project_bytes: number;
  user_sample_bytes: number;
  user_sample_count: number;
  factory_sample_bytes: number;
  factory_sample_count: number;
  patterns: number;
  sequences: number;
  songs: number;
}

/** A project database being read (bytes of its SST files). */
/** The pitch a sample slot really plays at (tuning.rs). */
export interface Tuning {
  /** MIDI note with decimals: the key center that would match it. */
  pitch: number;
  /** + = sharp: the sample is higher than its key center. */
  cents: number;
  /** Share of the analysed windows that agree (0..1). */
  clarity: number;
}

/** How loud a sample slot plays (tuning.rs). */
export interface Level {
  /** RMS of its sounding part (within 20 dB of its loudest 50 ms), dBFS. */
  rms_db: number;
  peak_db: number;
}

/** Where Edit's loop point playback starts, and how long its parts last (seconds). */
export interface LoopPointPlay {
  start_frame: number;
  pre_secs: number;
  post_secs: number;
  gap_secs: number;
}

/** Edit decoding the samples of the multi-sample opened (files not decoded yet). */
export interface EditArmProgress {
  done: number;
  total: number;
  /** The `sample` names of the slots not decoded yet. */
  pending: string[];
}

export interface ProjectProgress {
  phase: string;
  done: number;
  total: number;
}

// ---- Card health check (src-tauri/src/health.rs) ----

export type IssueKind =
  | "missing_project_sample"
  | "unplayed_missing_project_sample"
  | "unknown_project_sound"
  | "missing_mapping_source"
  | "missing_elmulti_sample"
  | "unreadable_elmulti"
  | "missing_preset_sample"
  | "unreadable_preset"
  | "unreadable_project"
  | "incomplete_project"
  | "unsupported_project"
  | "unflushed_project_log"
  | "old_format_project"
  | "not_a_project_folder"
  | "unreadable_wav"
  | "not48k"
  | "junk_file"
  | "asd_file";

export type Severity = "error" | "warning" | "info";

export interface Issue {
  kind: IssueKind;
  severity: Severity;
  /** Relative to the card root. */
  path: string;
  detail: string;
  size: number;
  /** Where a project plays the file: "A02 track 5 (Single Player)"… */
  places: string[];
  /** For a missing file: files of the same name elsewhere under User/, likeliest first (5 at most). */
  found_at: string[];
  /** For a finding about a project: its folder name. */
  project: string | null;
}

export interface UnusedFile {
  rel: string;
  size: number;
}

export interface KindCount {
  kind: IssueKind;
  severity: Severity;
  count: number;
  bytes: number;
}

export interface HealthProgress {
  phase: string;
  done: number;
  total: number;
}

export type HealthDone = ({ kind: "finished" } & HealthReport) | { kind: "failed"; message: string };

export interface HealthReport {
  card_root: string;
  projects: number;
  elmultis: number;
  presets: number;
  audio_files: number;
  issues: Issue[];
  by_kind: KindCount[];
  unused: UnusedFile[];
  unused_bytes: number;
  errors: number;
  warnings: number;
}

// ---- Samples: the card's audio files (src-tauri/src/library.rs, decode.rs) ----

export interface SampleFile {
  /** Relative to the card root, `/`-separated. */
  rel: string;
  size: number;
}

export interface AudioMeta {
  sample_rate: number;
  channels: number;
  bits_per_sample: number | null;
  frames: number | null;
}

export interface SampleMeta {
  rel: string;
  meta: AudioMeta | null;
  /** For a preset (`.tvpst`): its machine and the size of its multi-sample, also when it cannot be played. */
  preset: PresetMeta | null;
  error: string | null;
}

/** A Tonverk preset listed in Samples (src-tauri/src/library.rs). */
export interface PresetMeta {
  machine: "Single Player" | "Multi Player" | "Subtracks" | "MIDI" | "Grainer" | "Wavefinder" | "Waveswarmer" | "Stretcher" | "Unknown";
  /** 0 for a preset that cannot be played here (Grainer, Wavetable…), which also has an `error`. */
  key_zones: number;
  /** Distinct sample files it plays. */
  samples: number;
}

/** The setup of a preset (src-tauri/src/preset_setup.rs): values as a percentage of their range
 *  (signed from the centre for two-sided settings), `#n` for undocumented choices. */
export interface PresetSetup {
  machine: string;
  category: string;
  tags: string[];
  sections: SetupSection[];
  /** Every parameter as written in the file, grouped. */
  groups: { title: string; params: { key: string; value: string }[] }[];
}

export interface SetupSection {
  /** "" for the preset as a whole, "Pad 1 (kick.wav)" for a drum pad. */
  group: string;
  title: string;
  /** False for a part that does nothing (empty FX slot, LFO without destination, arpeggiator off). */
  active: boolean;
  /** `num`: the value as written when it is a number (0..1 for most settings). */
  params: { label: string; value: string; key: string; num: number | null }[];
}

/** A note from the MIDI input (src-tauri/src/commands.rs): velocity 0 = released, `note` null = all released. */
/** How a MIDI keyboard's velocity sets a note's level, as the Tonverk's VELOCITY TO VOL (live.rs `VelocityCurve`). */
export type VelocityCurve = "off" | "log" | "lin" | "exp";

export interface MidiNote {
  note: number | null;
  velocity: number;
}

/** A preset armed for playing from the computer keyboard (src-tauri/src/commands.rs). */
export interface ArmedPreset {
  machine: PresetMeta["machine"];
  key_zones: number;
  /** Lowest and highest key zone (MIDI). */
  low: number;
  high: number;
  /** Pitch of every key zone (MIDI), ascending. */
  pitches: number[];
  /** Sample files that could not be read: their notes are silent. */
  missing: string[];
}

/** Loop or one-shot (src-tauri/src/loop_hint.rs): `metadata` is certain, `name` a guess. */
export interface LoopHint {
  looped: boolean;
  reason: string;
  source: "metadata" | "name";
}

export interface Waveform {
  channels: number;
  sample_rate: number;
  frames: number;
  /** (min, max) per column, over all channels. */
  peaks: [number, number][];
  /** Peak level of the lows (< 200 Hz), mids and highs (> 2.5 kHz) per column, mono mix. */
  bands: [number, number, number][];
  loop_hint: LoopHint | null;
  /** Identifies the audition: `audition-wave` events with this token fill `peaks` while it decodes. */
  token: number;
  /** `peaks` is final. */
  complete: boolean;
}

/** Waveform of an audition still decoding (`audition-wave`). */
export interface AuditionWave {
  token: number;
  peaks: [number, number][];
  bands: [number, number, number][];
  done: boolean;
}

/** Lower-case card-relative paths: used by a project / .elmulti / preset, and played looped by one. */
export interface Usage {
  used: string[];
  looped: string[];
}

/** A file Clean Up offers to delete (`health::find_junk`). */
export interface JunkFile {
  /** Relative to the card root. */
  rel: string;
  size: number;
  kind: IssueKind;
}

// ---- 48 kHz conversion of unused WAV files (src-tauri/src/convert.rs) ----

export interface ConvertCandidate {
  rel: string;
  sample_rate: number;
  channels: number;
  bits_per_sample: number;
  size: number;
  new_size: number;
}

export interface ConvertSkip {
  rel: string;
  reason: string;
}

export interface ConvertPlan {
  card_root: string;
  candidates: ConvertCandidate[];
  skipped: ConvertSkip[];
  total_bytes: number;
  needed_bytes: number;
  available_bytes: number | null;
  enough_space: boolean;
  read_only: boolean;
  /** Unreadable projects / .elmulti / presets: "unused" cannot be trusted, the run is refused. */
  blockers: string[];
}

export interface ConvertProgress {
  phase: string;
  done: number;
  total: number;
  file: string;
}

export interface ConvertSummary {
  converted: number;
  bytes_before: number;
  bytes_after: number;
  failed: ConvertSkip[];
  cancelled: boolean;
  originals_kept_in: string | null;
}

export type ConvertDone = ({ kind: "finished" } & ConvertSummary) | { kind: "failed"; message: string };

// ---- Share Projects (src-tauri/src/share.rs) ----

export type ShareKind = "sample" | "wavetable" | "multi_sample";

export interface ShareFile {
  path: string;
  kind: ShareKind;
  bytes: number;
  factory: boolean;
}

export interface ShareProject {
  dir: string;
  name: string;
  firmware: string | null;
  active: boolean;
  error: string | null;
  project_bytes: number;
  files: ShareFile[];
  missing: string[];
}

export interface SharePlan {
  projects: ShareProject[];
}

export interface ShareOptions {
  projects: string[];
  include_factory: boolean;
}

export interface ShareProgress {
  done: number;
  total: number;
  file: string;
}

export interface ShareSummary {
  zip: string;
  projects: string[];
  files: number;
  bytes: number;
  zip_bytes: number;
  factory_left_out: number;
  missing: number;
}

export type ShareDone = ({ kind: "finished" } & ShareSummary) | { kind: "failed"; message: string };

// ---- Multi-sample preview (src-tauri/src/sampler.rs, templates.rs) ----

export interface NoteEvent {
  beat: number;
  note: number;
  velocity: number;
  beats: number;
}

export interface TemplateInfo {
  id: string;
  title: string;
  description: string;
}

export interface ElmultiEntry {
  name: string;
  path: string;
  key_zones: number;
}

export interface SlotUse {
  sample: string;
  zone_pitch: number;
  layer_velocity: number;
  notes: number;
  error: string | null;
}

export interface RenderInfo {
  duration_secs: number;
  sample_rate: number;
  channels: number;
  slots: SlotUse[];
  unmapped_notes: number;
  limited: boolean;
}

export interface PreviewSequence {
  events: NoteEvent[];
  low: number;
  high: number;
}

export interface RenderProgress {
  phase: string;
  done: number;
  total: number;
}

export type PreviewDone = ({ kind: "finished" } & PreviewResult) | { kind: "failed"; message: string };

export interface PreviewResult {
  info: RenderInfo;
  events: NoteEvent[];
  low: number;
  high: number;
  cached: boolean;
}

// Thin Out (src-tauri/src/thin.rs)
export interface ThinLevel {
  name: string;
  step: number;
  layers: number;
}

export interface ThinOptions {
  step: number;
  layers: number;
}

export interface ThinSource {
  path: string;
  dir: string;
  name: string;
  key_zones: number;
  low: number;
  high: number;
  step: number;
  layers: number;
  sample_count: number;
  bytes: number;
  missing: string[];
}

export interface ThinLayer {
  velocity: number;
  kept: boolean;
}

export interface ThinZone {
  pitch: number;
  note_name: string;
  kept: boolean;
  layers: ThinLayer[];
}

export interface ThinPlan {
  options: ThinOptions;
  zones: ThinZone[];
  key_zones: number;
  layers: number;
  sample_count: number;
  bytes: number;
}

export interface ThinProgress {
  done: number;
  total: number;
  file: string;
}

export interface ThinSummary {
  elmulti_path: string;
  dir: string;
  key_zones: number;
  sample_count: number;
  bytes: number;
}

export type ThinDone = ({ kind: "finished" } & ThinSummary) | { kind: "failed"; message: string };

// Normalize (src-tauri/src/normalize.rs)
export type NormalizeMode = "per_layer" | "whole";

export interface NormalizeOptions {
  mode: NormalizeMode;
  /** Level the loudest peak reaches, dBFS (≤ 0). */
  target_db: number;
}

export type NormalizeOutput = { kind: "new_folder"; parent: string; name: string } | { kind: "in_place" };

export interface SamplePeak {
  sample: string;
  peak_db: number | null;
  error: string | null;
}

export interface NormalizeCell {
  samples: string[];
  peak_db: number | null;
}

export interface NormalizeZone {
  pitch: number;
  note_name: string;
  layers: NormalizeCell[];
}

export interface NormalizeSource {
  path: string;
  dir: string;
  name: string;
  zones: NormalizeZone[];
  layers: number;
  samples: SamplePeak[];
  bytes: number;
}

export interface NormalizePlan {
  options: NormalizeOptions;
  layer_peak_db: (number | null)[];
  layer_gain_db: (number | null)[];
  file_gain_db: Record<string, number | null>;
  changed: number;
  shared: string[];
  unreadable: string[];
}

export interface NormalizeProgress {
  /** "Measuring" or "Writing". */
  phase: string;
  done: number;
  total: number;
  file: string;
}

export interface NormalizeSummary {
  elmulti_path: string;
  dir: string;
  changed: number;
  sample_count: number;
  min_gain_db: number | null;
  max_gain_db: number | null;
}

export type NormalizeDone = ({ kind: "finished" } & NormalizeSummary) | { kind: "failed"; message: string };

// ---------------------------------------------------------------- Kit Generator (kit.rs)

export type KitRole = "kick" | "snare" | "clap" | "rim" | "closed_hat" | "open_hat" | "tom" | "cymbal" | "perc";

/** A one-shot of the card the kits are drawn from. */
export interface PoolFile {
  /** Relative to the card root. */
  rel: string;
  size: number;
  role: KitRole | null;
}

/** What the live output got for a pad. */
export interface PadState {
  secs: number | null;
  error: string | null;
}

export interface SavedKit {
  path: string;
  /** Relative to the card root. */
  rel: string;
  samples: number;
}

/** Relink Missing Files (`relink.rs`). */
export interface MissingFile {
  wavetable: boolean;
  id: number;
  pool_slot: string | null;
  /** Card-relative path the project holds. */
  path: string;
  /** Where it plays; empty when no track plays it. */
  played_on: string[];
  /** Files of the same name on the card, likeliest first. */
  candidates: string[];
}

export interface ProjectRepair {
  dir: string;
  name: string;
  firmware: string | null;
  /** Why it cannot be repaired; null when it can. */
  blocked: string | null;
  missing: MissingFile[];
}

export interface RelinkPlan {
  projects: ProjectRepair[];
  active: string | null;
  read_only: boolean;
}

export interface Relink {
  wavetable: boolean;
  id: number;
  path: string;
}

// Record Test (src-tauri/src/record.rs)
export interface AudioInput {
  name: string;
  is_default: boolean;
}

export interface RecordTestParams {
  midi_out: string;
  /** 1..16 */
  channel: number;
  /** null = the system's default input. */
  audio_in: string | null;
  note: number;
  note_secs: number;
  gap_secs: number;
}

export interface RecordTestProgress {
  phase: string;
  elapsed: number;
  total: number;
}

export interface RecordNoteResult {
  velocity: number;
  sent_secs: number;
  /** null: no sound above the threshold. */
  onset_ms: number | null;
  /** dBFS, null = digital silence. */
  peak_db: number | null;
}

export interface RecordTestResult {
  path: string;
  midi_out: string;
  audio_in: string;
  rate: number;
  channels: number;
  sample_format: string;
  secs: number;
  noise_rms_db: number | null;
  noise_peak_db: number | null;
  onset_threshold_db: number;
  peak_db: number | null;
  clipped: boolean;
  input_errors: number;
  notes: RecordNoteResult[];
}

export type RecordTestDone = ({ kind: "finished" } & RecordTestResult) | { kind: "failed"; message: string };

// Find Loop (src-tauri/src/loop_finder.rs)
export type LoopQuality = "good" | "fair" | "poor";

export interface LoopSuggestion {
  loop_start: number;
  loop_end: number;
  loop_crossfade: number;
  /** How much the two sides of the loop point differ: 0 = identical. */
  mismatch: number;
  quality: LoopQuality;
}

// Edit's waveform and live keyboard (src-tauri/src/slot_audio.rs)
/** Frames `from..to` of a slot in columns of min / max over every channel; one column per frame when zoomed in. */
export interface SlotPeaks {
  frames: number;
  sample_rate: number;
  channels: number;
  from: number;
  to: number;
  min: number[];
  max: number[];
}

export interface ArmedEdit {
  pitches: number[];
  /** Sample files that could not be read: the notes going to them are silent. */
  missing: string[];
}

/** Where a voice of the live instrument is in its sample (src-tauri/src/live.rs). */
export interface Playhead {
  /** Higher for a later note. */
  id: number;
  note: number;
  velocity: number;
  zone: number;
  layer: number;
  slot: number;
  /** Frame of the sample being played (inside the loop once it wrapped). */
  frame: number;
  held: boolean;
  /** 1 while held, falling to 0 over the release. */
  level: number;
}

/** An amplitude envelope as on the Tonverk's AMP page, in seconds (sustain 0..1): listening only, a
 *  multi-sample holds none (src-tauri/src/sampler.rs). */
export interface Envelope {
  delay: number;
  attack: number;
  hold: number;
  decay: number;
  sustain: number;
  release: number;
}
