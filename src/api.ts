import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  IndexProgress,
  ArmedEdit,
  Envelope,
  Playhead,
  SlotPeaks,
  RenderCandidate,
  LoopSuggestion,
  SampleSlot,
  Job,
  SliceSummary,
  Relink,
  RelinkPlan,
  BackupDone,
  BackupProgress,
  BackupScan,
  BackupSettings,
  ElmultiEntry,
  HealthDone,
  HealthProgress,
  ConvertDone,
  ShareDone,
  ShareOptions,
  SharePlan,
  ShareProgress,
  ConvertPlan,
  ConvertProgress,
  JunkFile,
  ListProgress,
  SampleFile,
  ScanProgress,
  SampleMeta,
  ArmedPreset,
  PadState,
  PoolFile,
  SavedKit,
  MidiNote,
  VelocityCurve,
  PresetSetup,
  Waveform,
  AuditionWave,
  Usage,
  EditArmProgress,
  ProjectProgress,
  Plan,
  PlanParams,
  Preset,
  PreviewDone,
  PreviewSequence,
  RenderProgress,
  ProjectInfo,
  SdCard,
  SliceDone,
  SlotResult,
  StorageDone,
  StorageProgress,
  TemplateInfo,
  WavInfo,
} from "./types";

export const api = {
  defaultParams: () => invoke<PlanParams>("default_params"),
  computePlan: (params: PlanParams) => invoke<Plan>("compute_plan", { params }),
  listJobs: () => invoke<Job[]>("list_jobs"),
  /** Starts a multi-sample: its MIDI file and plan, kept in Tontools' own folder. */
  createJob: (params: PlanParams, name: string) => invoke<Job>("create_job", { params, name }),
  deleteJob: (id: string) => invoke<void>("delete_job", { id }),
  /** Records a job's slicing: it moves to the history. */
  markJobSliced: (id: string, summary: SliceSummary) => invoke<Job>("mark_job_sliced", { id, summary }),

  listPresets: () => invoke<Preset[]>("list_presets"),
  savePreset: (name: string, params: PlanParams) => invoke<Preset[]>("save_preset", { name, params }),
  deletePreset: (name: string) => invoke<Preset[]>("delete_preset", { name }),
  saveLastParams: (params: PlanParams) => invoke<void>("save_last_params", { params }),
  loadLastParams: () => invoke<PlanParams | null>("load_last_params"),

  inspectWav: (path: string) => invoke<WavInfo>("inspect_wav", { path }),
  /** The job's render in the DAW's export folder, null while there is none (render_watch.rs). */
  listRenders: (dir: string, since: number, minSecs: number) => invoke<RenderCandidate[]>("list_renders", { dir, since, minSecs }),
  startSlice: (plan: Plan, wavPath: string, parentDir: string, name: string, normalize: NormalizeOptions | null) =>
    invoke<void>("start_slice", { plan, wavPath, parentDir, name, normalize }),
  onSliceNormalizeProgress: (cb: (p: NormalizeProgress) => void): Promise<UnlistenFn> =>
    listen<NormalizeProgress>("slice-normalize-progress", (e) => cb(e.payload)),
  onSliceProgress: (cb: (r: SlotResult) => void): Promise<UnlistenFn> =>
    listen<SlotResult>("slice-progress", (e) => cb(e.payload)),
  onSliceDone: (cb: (r: SliceDone) => void): Promise<UnlistenFn> =>
    listen<SliceDone>("slice-done", (e) => cb(e.payload)),

  playSample: (path: string) => invoke<void>("play_sample", { path }),
  stopPlayback: () => invoke<void>("stop_playback"),
  setMasterVolume: (gain: number) => invoke<void>("set_master_volume", { gain }),
  playbackPosition: () => invoke<number | null>("playback_position"),

  detectSdCards: () => invoke<SdCard[]>("detect_sd_cards"),
  /** The card root of `path` (the root itself or its User folder); rejects anything else. */
  validateCard: (path: string) => invoke<string>("validate_card", { path }),
  scanBackup: (source: string, dest: string) => invoke<BackupScan>("scan_backup", { source, dest }),
  onBackupScanProgress: (cb: (p: ScanProgress) => void): Promise<UnlistenFn> =>
    listen<ScanProgress>("backup-scan-progress", (e) => cb(e.payload)),
  startBackup: (source: string, dest: string, deleteExtras: boolean) =>
    invoke<void>("start_backup", { source, dest, deleteExtras }),
  cancelBackup: () => invoke<void>("cancel_backup"),
  isReadOnly: (path: string) => invoke<boolean>("is_read_only", { path }),
  keyboardLayout: () => invoke<string | null>("keyboard_layout"),
  loadCard: () => invoke<string | null>("load_card"),
  saveCard: (root: string | null) => invoke<void>("save_card", { root }),
  loadBackupSettings: () => invoke<BackupSettings>("load_backup_settings"),
  saveBackupSettings: (settings: BackupSettings) => invoke<void>("save_backup_settings", { settings }),
  onBackupProgress: (cb: (p: BackupProgress) => void): Promise<UnlistenFn> =>
    listen<BackupProgress>("backup-progress", (e) => cb(e.payload)),
  onBackupDone: (cb: (d: BackupDone) => void): Promise<UnlistenFn> =>
    listen<BackupDone>("backup-done", (e) => cb(e.payload)),

  indexCard: (card: string) => invoke<void>("index_card", { card }),
  /** A folder's index changed by itself (another program, a write of Tontools, a card taken out or put back). */
  onIndexChanged: (cb: (root: string) => void): Promise<UnlistenFn> => listen<string>("index-changed", (e) => cb(e.payload)),
  onIndexProgress: (cb: (p: IndexProgress) => void): Promise<UnlistenFn> =>
    listen<IndexProgress>("index-progress", (e) => cb(e.payload)),

  startStorageScan: (root: string, fresh = false) => invoke<void>("start_storage_scan", { root, fresh }),
  onStorageProgress: (cb: (p: StorageProgress) => void): Promise<UnlistenFn> =>
    listen<StorageProgress>("storage-progress", (e) => cb(e.payload)),
  onStorageDone: (cb: (d: StorageDone) => void): Promise<UnlistenFn> =>
    listen<StorageDone>("storage-done", (e) => cb(e.payload)),

  listProjects: (card: string) => invoke<string[]>("list_projects", { card }),
  inspectProject: (dir: string) => invoke<ProjectInfo>("inspect_project", { dir }),
  duplicateProject: (dir: string, newName: string) => invoke<string>("duplicate_project", { dir, newName }),
  renameProject: (dir: string, newName: string) => invoke<string>("rename_project", { dir, newName }),
  activeProject: (card: string) => invoke<string | null>("active_project", { card }),

  planConvert48k: (card: string) => invoke<ConvertPlan>("plan_convert_48k", { card }),
  startConvert48k: (card: string) => invoke<void>("start_convert_48k", { card }),
  cancelConvert48k: () => invoke<void>("cancel_convert_48k"),
  sharePlan: (card: string, fresh = false) => invoke<SharePlan>("share_plan", { card, fresh }),
  startShare: (card: string, options: ShareOptions, dest: string) => invoke<void>("start_share", { card, options, dest }),
  cancelShare: () => invoke<void>("cancel_share"),
  onShareProgress: (cb: (p: ShareProgress) => void): Promise<UnlistenFn> => listen<ShareProgress>("share-progress", (e) => cb(e.payload)),
  onShareDone: (cb: (d: ShareDone) => void): Promise<UnlistenFn> => listen<ShareDone>("share-done", (e) => cb(e.payload)),
  onConvertProgress: (cb: (p: ConvertProgress) => void): Promise<UnlistenFn> =>
    listen<ConvertProgress>("convert-progress", (e) => cb(e.payload)),
  onConvertDone: (cb: (d: ConvertDone) => void): Promise<UnlistenFn> =>
    listen<ConvertDone>("convert-done", (e) => cb(e.payload)),
  onEditArmProgress: (cb: (p: EditArmProgress) => void): Promise<UnlistenFn> =>
    listen<EditArmProgress>("edit-arm-progress", (e) => cb(e.payload)),
  onProjectProgress: (cb: (p: ProjectProgress) => void): Promise<UnlistenFn> =>
    listen<ProjectProgress>("project-progress", (e) => cb(e.payload)),
  /** The last check of the card (the app checks it by itself), null when none was made for it yet. */
  lastCardCheck: (card: string) => invoke<HealthDone | null>("last_card_check", { card }),
  onHealthProgress: (cb: (p: HealthProgress) => void): Promise<UnlistenFn> =>
    listen<HealthProgress>("health-progress", (e) => cb(e.payload)),
  onHealthDone: (cb: (d: HealthDone) => void): Promise<UnlistenFn> =>
    listen<HealthDone>("health-done", (e) => cb(e.payload)),
  onSamplesProgress: (cb: (p: ListProgress) => void): Promise<UnlistenFn> =>
    listen<ListProgress>("samples-progress", (e) => cb(e.payload)),
  /** `root`: the card root, or any folder. */
  listSamples: (root: string, fresh = false) => invoke<SampleFile[]>("list_samples", { root, fresh }),
  sampleMetas: (root: string, rels: string[]) => invoke<SampleMeta[]>("sample_metas", { root, rels }),
  usedSamples: (card: string) => invoke<Usage>("used_samples", { card }),
  /** `looped`: forced by the user, or null to follow the file's loop hint. */
  auditionSample: (root: string, rel: string, points: number, looped: boolean | null) => invoke<Waveform>("audition_sample", { root, rel, points, looped }),
  /** Decodes a preset's samples and arms it for playing from the computer keyboard. */
  armPreset: (root: string, rel: string) => invoke<ArmedPreset>("arm_preset", { root, rel }),
  disarmLive: () => invoke<void>("disarm_live"),
  /** One-shots of the card for the Kit Generator. */
  kitPool: (card: string, user: boolean, factory: boolean) => invoke<PoolFile[]>("kit_pool", { card, user, factory }),
  /** Arms 8 pads (card-relative paths, null = empty) in place of the instrument playing. */
  armKit: (card: string, pads: (string | null)[]) => invoke<PadState[]>("arm_kit", { card, pads }),
  preloadKits: (card: string, rels: string[]) => invoke<void>("preload_kits", { card, rels }),
  saveKit: (card: string, name: string, pads: (string | null)[]) => invoke<SavedKit>("save_kit", { card, name, pads }),
  presetSetup: (root: string, rel: string) => invoke<PresetSetup>("preset_setup", { root, rel }),
  /** Note on (velocity 1..127) or off (velocity 0) on the armed preset. */
  liveNote: (note: number, velocity: number) => invoke<void>("live_note", { note, velocity }),
  liveAllOff: () => invoke<void>("live_all_off"),
  /** Where the voices of the live instrument are in their samples. */
  livePlayheads: () => invoke<Playhead[]>("live_playheads"),
  listMidiInputs: () => invoke<string[]>("list_midi_inputs"),
  /** Opens the MIDI input called `name` (null closes it); returns its full name. */
  openMidiInput: (name: string | null) => invoke<string | null>("open_midi_input", { name }),
  setVelocityCurve: (curve: VelocityCurve) => invoke<void>("set_velocity_curve", { curve }),
  currentMidiInput: () => invoke<string | null>("current_midi_input"),
  onMidiNote: (cb: (n: MidiNote) => void): Promise<UnlistenFn> => listen<MidiNote>("midi-note", (e) => cb(e.payload)),
  seekAudition: (rel: string, secs: number, looped: boolean) => invoke<void>("seek_audition", { rel, secs, looped }),
  onAuditionWave: (cb: (w: AuditionWave) => void): Promise<UnlistenFn> =>
    listen<AuditionWave>("audition-wave", (e) => cb(e.payload)),
  stopAudition: () => invoke<void>("stop_audition"),
  setAuditionLoop: (looped: boolean) => invoke<void>("set_audition_loop", { looped }),
  relinkPlan: (card: string, fresh = false) => invoke<RelinkPlan>("relink_plan", { card, fresh }),
  /** Returns the write-ahead log written into the project. */
  relinkProject: (dir: string, changes: Relink[]) => invoke<string>("relink_project", { dir, changes }),
  scanJunk: (card: string, fresh = false) => invoke<JunkFile[]>("scan_junk", { card, fresh }),
  deleteJunk: (card: string, paths: string[]) => invoke<[number, string[]]>("delete_junk", { card, paths }),

  listElmultis: (dir: string) => invoke<ElmultiEntry[]>("list_elmultis", { dir }),
  listPreviewTemplates: () => invoke<TemplateInfo[]>("list_preview_templates"),
  previewSequence: (template: string, path: string | null) => invoke<PreviewSequence>("preview_sequence", { template, path }),
  startPreview: (path: string, template: string, bpm: number, releaseSecs: number, looped: boolean, continuePlayback: boolean) =>
    invoke<void>("start_preview", { path, template, bpm, releaseSecs, looped, continuePlayback }),
  onPreviewProgress: (cb: (p: RenderProgress) => void): Promise<UnlistenFn> =>
    listen<RenderProgress>("preview-progress", (e) => cb(e.payload)),
  onPreviewDone: (cb: (d: PreviewDone) => void): Promise<UnlistenFn> =>
    listen<PreviewDone>("preview-done", (e) => cb(e.payload)),
  replayPreview: (looped: boolean) => invoke<void>("replay_preview", { looped }),
  seekPreview: (looped: boolean, secs: number) => invoke<void>("seek_preview", { looped, secs }),
  exportPreview: (path: string) => invoke<void>("export_preview", { path }),
};

import type { ElMulti, LoadedElMulti, LoopPointPlay, Level, Tuning } from "./types";

export const editApi = {
  loadElmulti: (path: string) => invoke<LoadedElMulti>("load_elmulti", { path }),
  saveElmulti: (path: string, multi: ElMulti) => invoke<void>("save_elmulti", { path, multi }),
  /** A new .elmulti called `name` next to the one at `path` (samples shared); returns its path. */
  saveElmultiAs: (path: string, name: string, multi: ElMulti) => invoke<string>("save_elmulti_as", { path, name, multi }),
  sampleInfo: (path: string) => invoke<WavInfo>("sample_info", { path }),
  /** A sustain loop inside the trims, null when the sound has no held part (loop_finder.rs). */
  findLoop: (path: string, trimStart: number | null, trimEnd: number | null, timbre: boolean, minLoopSecs: number) =>
    invoke<LoopSuggestion | null>("find_loop", { path, trimStart, trimEnd, timbre, minLoopSecs }),
  /** Plays the sample as `slot` (its loop, saved or not) on a note held `heldSecs`. */
  playHeld: (path: string, slot: SampleSlot, heldSecs: number, envelope: Envelope | null) =>
    invoke<void>("play_held", { path, slot, heldSecs, envelope }),
  /** Plays the loop point of `slot` over and over (2 s before its end, the wrap, 2 s after its start, a
   *  short silence) until stopped; null when the slot does not loop. */
  /** The pitch the slot really plays at against `keyCenter`; null when it has no clear pitch. */
  measureTuning: (path: string, trimStart: number | null, trimEnd: number | null, keyCenter: number) =>
    invoke<Tuning | null>("measure_tuning", { path, trimStart, trimEnd, keyCenter }),
  /** How loud the slot plays between its trims; null for silence. */
  measureLevel: (path: string, trimStart: number | null, trimEnd: number | null) =>
    invoke<Level | null>("measure_level", { path, trimStart, trimEnd }),
  playLoopPoint: (path: string, slot: SampleSlot) => invoke<LoopPointPlay | null>("play_loop_point", { path, slot }),
  /** The loop of another layer carried over to this sample: zero crossings, trims, scored. */
  fitLoop: (path: string, trimStart: number | null, trimEnd: number | null, start: number, end: number, crossfade: number, timbre: boolean) =>
    invoke<LoopSuggestion | null>("fit_loop", { path, trimStart, trimEnd, start, end, crossfade, timbre }),
  slotPeaks: (path: string, from: number, to: number, points: number) => invoke<SlotPeaks>("slot_peaks", { path, from, to, points }),
  /** `frame` moved onto the nearest rising zero crossing within `radius` frames. */
  snapLoopPoint: (path: string, frame: number, radius: number) => invoke<number>("snap_loop_point", { path, frame, radius }),
  /** Arms the multi-sample as it is on screen for the keyboard; call again after each change. */
  armElmulti: (dir: string, multi: ElMulti, envelope: Envelope | null) => invoke<ArmedEdit>("arm_elmulti", { dir, multi, envelope }),
};

import type { ThinDone, ThinLevel, ThinOptions, ThinPlan, ThinProgress, ThinSource } from "./types";

export const thinApi = {
  levels: () => invoke<ThinLevel[]>("thin_levels"),
  inspect: (path: string) => invoke<ThinSource>("inspect_thin", { path }),
  plan: (path: string, options: ThinOptions) => invoke<ThinPlan>("plan_thin", { path, options }),
  start: (path: string, options: ThinOptions, parent: string, name: string) =>
    invoke<void>("start_thin", { path, options, parent, name }),
  onProgress: (cb: (p: ThinProgress) => void): Promise<UnlistenFn> =>
    listen<ThinProgress>("thin-progress", (e) => cb(e.payload)),
  onDone: (cb: (d: ThinDone) => void): Promise<UnlistenFn> => listen<ThinDone>("thin-done", (e) => cb(e.payload)),
};

import type { NormalizeDone, NormalizeOptions, NormalizeOutput, NormalizePlan, NormalizeProgress, NormalizeSource } from "./types";

export const normalizeApi = {
  /** Measures the peak of every file (`normalize-progress`, phase "Measuring"). */
  inspect: (path: string) => invoke<NormalizeSource>("inspect_normalize", { path }),
  plan: (source: NormalizeSource, options: NormalizeOptions) => invoke<NormalizePlan>("plan_normalize", { source, options }),
  start: (path: string, options: NormalizeOptions, output: NormalizeOutput) => invoke<void>("start_normalize", { path, options, output }),
  onProgress: (cb: (p: NormalizeProgress) => void): Promise<UnlistenFn> =>
    listen<NormalizeProgress>("normalize-progress", (e) => cb(e.payload)),
  onDone: (cb: (d: NormalizeDone) => void): Promise<UnlistenFn> => listen<NormalizeDone>("normalize-done", (e) => cb(e.payload)),
};

import type { AudioInput, RecordTestDone, RecordTestParams, RecordTestProgress } from "./types";

export const recordApi = {
  midiOutputs: () => invoke<string[]>("list_midi_outputs"),
  audioInputs: () => invoke<AudioInput[]>("list_audio_inputs"),
  start: (params: RecordTestParams) => invoke<void>("start_record_test", { params }),
  onProgress: (cb: (p: RecordTestProgress) => void): Promise<UnlistenFn> =>
    listen<RecordTestProgress>("record-test-progress", (e) => cb(e.payload)),
  onDone: (cb: (d: RecordTestDone) => void): Promise<UnlistenFn> => listen<RecordTestDone>("record-test-done", (e) => cb(e.payload)),
};
