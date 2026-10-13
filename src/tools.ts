// Registry of the tools offered by Tontools. The Home screen and the tab bar are built from it:
// adding a feature = adding an entry here (and a view in App.vue once it is available).

export type ToolId = "generate" | "slice" | "edit" | "sd_backup";

export type ToolStatus = "available" | "planned";

export interface Tool {
  id: ToolId;
  title: string;
  /** One line shown on the Home card. */
  description: string;
  group: string;
  status: ToolStatus;
}

export const TOOL_GROUPS = ["Multi-sample kit", "Tonverk utilities"] as const;

export const TOOLS: Tool[] = [
  {
    id: "generate",
    title: "Generate",
    description: "Build the MIDI file and the plan that drive a VST render in Ableton Live, from a preset or custom key range, velocity layers and timing.",
    group: "Multi-sample kit",
    status: "available",
  },
  {
    id: "slice",
    title: "Slice",
    description: "Cut the rendered WAV into one sample per key zone and velocity layer, and write the .elmulti multi-sample.",
    group: "Multi-sample kit",
    status: "available",
  },
  {
    id: "edit",
    title: "Edit",
    description: "Open an .elmulti: rename it, move velocity layer thresholds, adjust trim per sample slot.",
    group: "Multi-sample kit",
    status: "available",
  },
  {
    id: "sd_backup",
    title: "SD Card Backup",
    description: "Back up the Tonverk's User SD card to a dated folder on disk, copying only what changed.",
    group: "Tonverk utilities",
    status: "planned",
  },
];

export const availableTools = (): Tool[] => TOOLS.filter((t) => t.status === "available");
