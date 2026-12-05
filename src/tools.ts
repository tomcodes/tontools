// Registry of the tools offered by Tontools. The Home screen and the top bar are built from it:
// adding a feature = adding an entry here (and a view in App.vue once it is available).
// SD card tools are grouped by what they do to the card: inspect (read only), fix (writes), backup.

import type { Component } from "vue";
import {
  ArrowLeftRight,
  AudioWaveform,
  BrushCleaning,
  AudioLines,
  ChartPie,
  Dices,
  Combine,
  Feather,
  FileMusic,
  FolderCog,
  FolderSearch,
  Gauge,
  Grid3x3,
  HardDrive,
  HeartPulse,
  KeyboardMusic,
  Link,
  ListMusic,
  Mic,
  RotateCcw,
  Shuffle,
  SlidersHorizontal,
  Target,
  Wrench,
} from "lucide-vue-next";

export type ToolId =
  | "new_multisample"
  | "record_test"
  | "edit"
  | "multi_preview"
  | "normalize"
  | "thin_out"
  | "kit_from_folder"
  | "kit_generator"
  | "round_robin"
  | "merge"
  | "root_detect"
  | "chop"
  | "browser"
  | "sfz_convert"
  | "sample_prep"
  | "sd_backup"
  | "sd_restore"
  | "sd_report"
  | "project_inspector"
  | "rename_fix"
  | "relink"
  | "card_health"
  | "samples"
  | "clean_up"
  | "convert_48k";

/** `experimental`: built, but not fully tested yet (not checked on the device): shown on Home with an
 * "Experimental" badge, and its screen opens with a warning (App.vue). */
export type ToolStatus = "available" | "experimental" | "planned";

export interface Tool {
  id: ToolId;
  title: string;
  /** A few words on Home, under the title. */
  short?: string;
  /** The full description, shown on Home on hover. */
  description: string;
  group: string;
  status: ToolStatus;
  /** Lucide icon shown on the Home card and in the top bar. */
  icon: Component;
  /** Changes files on the SD card: badged on Home, dimmed while the card is write-protected. */
  writes?: boolean;
  /** Position in the multi-sample workflow (New Multi-sample → Edit / Preview → Thin Out). */
  step?: number;
}

export interface ToolGroup {
  name: string;
  /** Shown under the group title on Home: a few words. */
  hint: string;
}

export const TOOL_GROUPS: ToolGroup[] = [
  { name: "Multi-samples", hint: "From a VST render to the card, step by step" },
  { name: "Drum kits", hint: "Drum sets for the Subtracks machine" },
  { name: "SD Card · Inspect", hint: "Read only" },
  { name: "SD Card · Fix", hint: "Writes to the card: back it up first" },
  { name: "SD Card · Backup", hint: "A copy of the whole card on disk" },
];

export const TOOLS: Tool[] = [
  {
    id: "new_multisample",
    title: "New Multi-sample",
    short: "From a VST in your DAW to a multi-sample on the card",
    description: "Pick the key range, velocity layers and timing, drag the MIDI file into your DAW, render, then drop the render: it is sliced into a multi-sample on the card.",
    group: "Multi-samples",
    status: "available",
    icon: FileMusic,
    step: 1,
  },
  {
    id: "record_test",
    title: "Record Test",
    short: "Play a note on an instrument and record it",
    description: "Check that Tontools can play an instrument over MIDI and record its audio: one note at three velocities, then the noise floor, the delay before each sound and its level.",
    group: "Multi-samples",
    status: "experimental",
    icon: Mic,
  },
  {
    id: "edit",
    title: "Edit",
    short: "Loops, velocity layers, name",
    description: "Open an .elmulti: find or draw the loop of each sample slot on its waveform, play the result from the keyboard, move velocity layer thresholds, rename it.",
    group: "Multi-samples",
    status: "available",
    icon: SlidersHorizontal,
    step: 2,
  },
  {
    id: "multi_preview",
    title: "Preview",
    short: "Hear a multi-sample on ready-made notes",
    description: "Audition a multi-sample from the card with ready-made note sequences: keys, bass, pads, chromatic sweep, velocity ramp. Export the result as WAV.",
    group: "Multi-samples",
    status: "available",
    icon: AudioLines,
    step: 2,
  },
  {
    id: "normalize",
    title: "Normalize",
    description: "Measure peak and loudness per sample slot and level a whole multi-sample so velocity layers stay consistent.",
    group: "Multi-samples",
    status: "planned",
    icon: Gauge,
  },
  {
    id: "thin_out",
    title: "Thin Out",
    short: "A lighter multi-sample, no re-render",
    description: "Derive a lighter multi-sample from a heavy one without re-rendering: pick a detail level, keep fewer key zones and velocity layers, copy only those samples.",
    group: "Multi-samples",
    status: "available",
    icon: Feather,
    step: 3,
  },
  {
    id: "kit_generator",
    title: "Kit Generator",
    short: "Random drum kits from your one-shots",
    description: "Draw drum kits at random from the one-shots of the card, by sound (kick, snare, hats…) or in chaos, play them, replace a pad on the fly, and save the one you like as a drum set.",
    group: "Drum kits",
    status: "available",
    icon: Dices,
    writes: true,
  },
  {
    id: "kit_from_folder",
    title: "Kit from Folder",
    description: "Turn a folder of one-shots into a multi-sample, one key zone per file, in alphabetical or chromatic order.",
    group: "Multi-samples",
    status: "planned",
    icon: FolderCog,
  },
  {
    id: "round_robin",
    title: "Round Robin",
    description: "Render several takes per note and map them as alternating sample slots inside each velocity layer.",
    group: "Multi-samples",
    status: "planned",
    icon: Shuffle,
  },
  {
    id: "merge",
    title: "Merge",
    description: "Combine two multi-samples into one: stack them as extra velocity layers or interleave their key zones.",
    group: "Multi-samples",
    status: "planned",
    icon: Combine,
  },
  {
    id: "root_detect",
    title: "Root Note Detect",
    description: "Detect the pitch of each sample and set its key zone and key center automatically, for samples not rendered from a plan.",
    group: "Multi-samples",
    status: "planned",
    icon: Target,
  },
  {
    id: "chop",
    title: "Chop",
    description: "Split a loop or a long recording into equal or transient-based slices and map them across the keyboard.",
    group: "Multi-samples",
    status: "planned",
    icon: Grid3x3,
  },
  {
    id: "browser",
    title: "Browser",
    description: "Browse multi-samples on disk or on the SD card and play them from an on-screen keyboard with velocity.",
    group: "Multi-samples",
    status: "planned",
    icon: KeyboardMusic,
  },
  {
    id: "sfz_convert",
    title: "SFZ Import / Export",
    description: "Convert between .elmulti and SFZ or DecentSampler so instruments can move to and from other samplers.",
    group: "Multi-samples",
    status: "planned",
    icon: ArrowLeftRight,
  },
  {
    id: "sample_prep",
    title: "Sample Prep",
    description: "Batch-convert samples for the Tonverk: resample to 48 kHz, 24-bit, mono or stereo, trim leading silence.",
    group: "Multi-samples",
    status: "planned",
    icon: Wrench,
  },
  {
    id: "card_health",
    title: "Health Check",
    short: "What is missing or broken on the card",
    description: "One read-only pass over the card: samples missing from projects, multi-samples and presets, broken files, leftover junk, and the audio files nothing references.",
    group: "SD Card · Inspect",
    status: "available",
    icon: HeartPulse,
  },
  {
    id: "samples",
    title: "Samples",
    short: "Browse and listen to every sample",
    description: "Every sample on the card, yours and the factory library's: browse the folders or search by name, and listen with the arrow keys. WAV, AIFF and FLAC.",
    group: "SD Card · Inspect",
    status: "available",
    icon: ListMusic,
  },
  {
    id: "sd_report",
    title: "Storage Report",
    short: "What takes the space, as a treemap",
    description: "A WinDirStat-style treemap of the card: size per folder and multi-sample at a glance, totals per file type, largest files.",
    group: "SD Card · Inspect",
    status: "available",
    icon: ChartPie,
  },
  {
    id: "project_inspector",
    title: "Projects",
    short: "What each project uses; duplicate, rename",
    description: "Every project on the card and what it uses: samples and multi-samples, flagging files missing from the card. Duplicate or rename a project.",
    group: "SD Card · Inspect",
    status: "available",
    icon: FolderSearch,
  },
  {
    id: "clean_up",
    title: "Clean Up",
    short: "Delete computer junk and .asd files",
    description: "Delete the junk computers leave on the card (.DS_Store, ._ files, Thumbs.db…) and Ableton's .asd analysis files.",
    group: "SD Card · Fix",
    status: "available",
    icon: BrushCleaning,
    writes: true,
  },
  {
    id: "convert_48k",
    title: "Convert to 48 kHz",
    short: "Resample the WAV files nothing uses",
    description: "Resample to 48 kHz the WAV files nothing on the card uses, in place, through a checked copy. Projects, presets and multi-samples are never touched.",
    group: "SD Card · Fix",
    status: "available",
    icon: AudioWaveform,
    writes: true,
  },
  {
    id: "relink",
    title: "Relink Missing Files",
    short: "Point projects at moved samples",
    description: "Point projects at the samples and wavetables that were moved or renamed on the card.",
    group: "SD Card · Fix",
    status: "experimental",
    icon: Link,
    writes: true,
  },
  {
    id: "rename_fix",
    title: "Rename & Relink",
    description: "Rename a multi-sample folder and .elmulti, then update the presets and projects that point to the old path.",
    group: "SD Card · Fix",
    status: "planned",
    icon: Link,
    writes: true,
  },
  {
    id: "sd_backup",
    title: "Backup",
    short: "Mirror the card into a folder on disk",
    description: "Mirror the whole card into one folder on disk, copying only what changed.",
    group: "SD Card · Backup",
    status: "available",
    icon: HardDrive,
  },
  {
    id: "sd_restore",
    title: "Restore",
    description: "Put a previous backup back onto the card, whole or one folder at a time, with a dry run first.",
    group: "SD Card · Backup",
    status: "planned",
    icon: RotateCcw,
    writes: true,
  },
];
