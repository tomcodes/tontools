// Registry of the tools offered by Tontools. The Home screen and the tab bar are built from it:
// adding a feature = adding an entry here (and a view in App.vue once it is available).

import type { Component } from "vue";
import {
  ArrowLeftRight,
  AudioLines,
  ChartPie,
  Combine,
  Compass,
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
  RotateCcw,
  Scissors,
  Shuffle,
  SlidersHorizontal,
  Target,
  Wrench,
} from "lucide-vue-next";

export type ToolId =
  | "generate"
  | "slice"
  | "edit"
  | "multi_preview"
  | "normalize"
  | "thin_out"
  | "kit_from_folder"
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
  | "project_manager"
  | "project_inspector"
  | "rename_fix"
  | "card_health";

export type ToolStatus = "available" | "planned";

export interface Tool {
  id: ToolId;
  title: string;
  /** One line shown on the Home card. */
  description: string;
  group: string;
  status: ToolStatus;
  /** Lucide icon shown on the Home card and in the top bar. */
  icon: Component;
}

export const TOOL_GROUPS = ["Multi-sample kit", "Utilities"] as const;

export const TOOLS: Tool[] = [
  {
    id: "generate",
    title: "Generate",
    description: "Build the MIDI file and the plan that drive a VST render in Ableton Live, from a preset or custom key range, velocity layers and timing.",
    group: "Multi-sample kit",
    status: "available",
    icon: FileMusic,
  },
  {
    id: "slice",
    title: "Slice",
    description: "Cut the rendered WAV into one sample per key zone and velocity layer, and write the .elmulti multi-sample.",
    group: "Multi-sample kit",
    status: "available",
    icon: Scissors,
  },
  {
    id: "edit",
    title: "Edit",
    description: "Open an .elmulti: rename it, move velocity layer thresholds, adjust trim per sample slot.",
    group: "Multi-sample kit",
    status: "available",
    icon: SlidersHorizontal,
  },
  {
    id: "multi_preview",
    title: "Preview",
    description: "Audition a multi-sample from the card with ready-made note sequences: keys, bass, pads, chromatic sweep, velocity ramp. Export the result as WAV.",
    group: "Multi-sample kit",
    status: "available",
    icon: AudioLines,
  },
  {
    id: "normalize",
    title: "Normalize",
    description: "Measure peak and loudness per sample slot and level a whole multi-sample so velocity layers stay consistent.",
    group: "Multi-sample kit",
    status: "planned",
    icon: Gauge,
  },
  {
    id: "thin_out",
    title: "Thin Out",
    description: "Derive a lighter multi-sample from a heavy one without re-rendering: pick a detail level, keep fewer key zones and velocity layers, copy only those samples.",
    group: "Multi-sample kit",
    status: "available",
    icon: Feather,
  },
  {
    id: "kit_from_folder",
    title: "Kit from Folder",
    description: "Turn a folder of one-shots into a multi-sample, one key zone per file, in alphabetical or chromatic order.",
    group: "Multi-sample kit",
    status: "planned",
    icon: FolderCog,
  },
  {
    id: "round_robin",
    title: "Round Robin",
    description: "Render several takes per note and map them as alternating sample slots inside each velocity layer.",
    group: "Multi-sample kit",
    status: "planned",
    icon: Shuffle,
  },
  {
    id: "merge",
    title: "Merge",
    description: "Combine two multi-samples into one: stack them as extra velocity layers or interleave their key zones.",
    group: "Multi-sample kit",
    status: "planned",
    icon: Combine,
  },
  {
    id: "root_detect",
    title: "Root Note Detect",
    description: "Detect the pitch of each sample and set its key zone and key center automatically, for samples not rendered from a plan.",
    group: "Multi-sample kit",
    status: "planned",
    icon: Target,
  },
  {
    id: "chop",
    title: "Chop",
    description: "Split a loop or a long recording into equal or transient-based slices and map them across the keyboard.",
    group: "Multi-sample kit",
    status: "planned",
    icon: Grid3x3,
  },
  {
    id: "browser",
    title: "Browser",
    description: "Browse multi-samples on disk or on the SD card and play them from an on-screen keyboard with velocity.",
    group: "Multi-sample kit",
    status: "planned",
    icon: KeyboardMusic,
  },
  {
    id: "sfz_convert",
    title: "SFZ Import / Export",
    description: "Convert between .elmulti and SFZ or DecentSampler so instruments can move to and from other samplers.",
    group: "Multi-sample kit",
    status: "planned",
    icon: ArrowLeftRight,
  },
  {
    id: "sample_prep",
    title: "Sample Prep",
    description: "Batch-convert samples for the Tonverk: resample to 48 kHz, 24-bit, mono or stereo, trim leading silence.",
    group: "Utilities",
    status: "planned",
    icon: Wrench,
  },
  {
    id: "sd_backup",
    title: "SD Card Backup",
    description: "Mirror the User folder of the SD card, and only that folder, into one folder on disk, copying only what changed.",
    group: "Utilities",
    status: "available",
    icon: HardDrive,
  },
  {
    id: "sd_restore",
    title: "SD Card Restore",
    description: "Put a previous backup back onto the User SD card, whole or one folder at a time, with a dry run first.",
    group: "Utilities",
    status: "planned",
    icon: RotateCcw,
  },
  {
    id: "sd_report",
    title: "Storage Report",
    description: "A WinDirStat-style treemap of the User SD card: size per folder and multi-sample at a glance, totals per file type, largest files.",
    group: "Utilities",
    status: "available",
    icon: ChartPie,
  },
  {
    id: "project_inspector",
    title: "Project Inspector",
    description: "Open a Tonverk project from the card and list every sample and multi-sample it references, flagging files missing from the card.",
    group: "Utilities",
    status: "available",
    icon: FolderSearch,
  },
  {
    id: "rename_fix",
    title: "Rename & Relink",
    description: "Rename a multi-sample folder and .elmulti, then update the presets and projects that point to the old path.",
    group: "Utilities",
    status: "planned",
    icon: Link,
  },
  {
    id: "card_health",
    title: "Card Health Check",
    description: "One pass over the User SD card: samples missing from projects and multi-samples, broken files, leftover junk, and the audio files nothing references.",
    group: "Utilities",
    status: "available",
    icon: HeartPulse,
  },
  {
    id: "project_manager",
    title: "Project Manager",
    description: "List the projects on the SD card, rename, duplicate or archive them, and see which multi-samples each one uses.",
    group: "Utilities",
    status: "planned",
    icon: Compass,
  },
];

