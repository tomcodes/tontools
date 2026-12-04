import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { HealthProgress, HealthReport, Issue, IssueKind, Severity, UnusedFile } from "../types";
import { useCardStore } from "./card";

export const KIND_LABEL: Record<IssueKind, string> = {
  missing_project_sample: "Samples and wavetables missing from projects",
  unplayed_missing_project_sample: "Missing samples and wavetables no track plays",
  unknown_project_sound: "Tracks playing a sound the project no longer holds",
  missing_mapping_source: "Multi-sample source files gone",
  missing_elmulti_sample: "Samples missing from .elmulti files",
  unreadable_elmulti: "Unreadable .elmulti files",
  missing_preset_sample: "Samples missing from presets",
  unreadable_preset: "Unreadable presets",
  unreadable_project: "Unreadable projects",
  incomplete_project: "Projects with files missing from their database",
  unsupported_project: "Projects in an unknown format",
  unflushed_project_log: "Projects whose last changes could not be read",
  old_format_project: "Projects saved before firmware 1.5.0",
  not_a_project_folder: "Folders in Projects that are not projects",
  unreadable_wav: "Unreadable WAV files",
  not48k: "Not 48 kHz",
  junk_file: "Computer junk files",
  asd_file: "Ableton .asd files",
};

/** One line under a group of findings: what it means, what to do. */
export const KIND_HINT: Record<IssueKind, string> = {
  missing_project_sample: "These tracks play silence. Put the file back, or load the sound again on the Tonverk.",
  unplayed_missing_project_sample: "Still in the project's pool, but no track plays them: unload them from the pool on the Tonverk to clear the message.",
  unknown_project_sound: "The track points at a sound the project does not have, so it most likely plays nothing. Load a sound on it on the Tonverk.",
  missing_mapping_source: "The project keeps its own copy of the multi-sample, so it still plays. Only the file it was loaded from is gone.",
  missing_elmulti_sample: "The multi-sample points at a file that is not next to it: those key zones are silent.",
  unreadable_elmulti: "The file could not be read. Open it in Edit or fix it by hand.",
  missing_preset_sample: "The preset points at this file by its full path on the card. Put it back there, or fix the preset on the Tonverk and save it.",
  unreadable_preset: "The .tvpst file could not be read.",
  unreadable_project: "The project database could not be read.",
  incomplete_project: "The Tonverk was switched off while it was saving: the new files never reached the card, so the project's files no longer hold it.",
  unsupported_project: "Saved by a firmware this version of Tontools does not know yet: its files could not be checked. Look for a newer Tontools.",
  unflushed_project_log: "The Tonverk kept the last changes in a log Tontools could not read: this report may miss what they use.",
  not_a_project_folder: "The Tonverk lists every folder in Projects as a project, and shows an error when you open one of these. Move them elsewhere on the card.",
  old_format_project: "Firmware 1.5.0 converts these for good the first time it opens them. Back up the card before.",
  unreadable_wav: "Not a readable WAV file.",
  not48k: "They play, resampled on the fly. The ones nothing uses can be converted in place.",
  junk_file: ".DS_Store, ._* and friends, left by a computer. Safe to delete.",
  asd_file: "Analysis files Ableton Live writes next to samples. Safe to delete.",
};

/** The fine print, shown on hover (ⓘ). */
export const KIND_NOTE: Partial<Record<IssueKind, string>> = {
  missing_project_sample:
    "The pattern and track come from each pattern's sound settings, read the way Tontools understands them (Elektron does not document this). The Tonverk may give other counts: it seems to count a missing wavetable as a missing sample too.",
  unplayed_missing_project_sample:
    "Sample locks on sequencer steps are not read: check those patterns before unloading. The Tonverk still reports these as missing.",
  unknown_project_sound:
    "Read from each pattern's sound settings the way Tontools understands them (Elektron does not document this), for projects saved by firmware 1.5.0 or later.",
  incomplete_project:
    "While saving, the Tonverk deletes the old files of the project, then writes the new ones. If it is switched off before the card has written them, the folder no longer holds the project. Wait for the spinner at the top left to stop before switching off.",
  old_format_project: "There is no way back to an older firmware. Nothing to do if the Tonverk is still on an older firmware.",
  not48k: "The Tonverk prefers 48 kHz. Whole sample libraries are 44.1 kHz and play fine.",
};

/** Kinds about one project, shown in its card. */
const PROJECT_KINDS = new Set<IssueKind>([
  "missing_project_sample",
  "unplayed_missing_project_sample",
  "unknown_project_sound",
  "missing_mapping_source",
  "unreadable_project",
  "incomplete_project",
  "unsupported_project",
  "unflushed_project_log",
  "old_format_project",
]);

/** Kinds that become a line of a project's card, in this order (the others are badges on its title). */
const PROJECT_LINES: IssueKind[] = [
  "incomplete_project",
  "unreadable_project",
  "unsupported_project",
  "missing_project_sample",
  "unknown_project_sound",
  "unplayed_missing_project_sample",
  "missing_mapping_source",
  "unflushed_project_log",
];

const RANK: Record<Severity, number> = { error: 0, warning: 1, info: 2 };

export interface FindingGroup {
  key: string;
  kind: IssueKind;
  severity: Severity;
  issues: Issue[];
  /** Of them, the ones whose file was found elsewhere on the card under the same name. */
  moved: number;
}

export interface ProjectFindings {
  key: string;
  name: string;
  /** Saved before firmware 1.5.0. */
  oldFormat: boolean;
  severity: Severity;
  groups: FindingGroup[];
}

export interface UnusedFolder {
  key: string;
  folder: string;
  files: UnusedFile[];
  bytes: number;
}

/** Folder an unused file is summed under: at most three levels below the card root. */
function unusedFolder(rel: string): string {
  const parts = rel.split("/");
  return parts.slice(0, Math.min(parts.length - 1, 3)).join("/");
}

function group(key: string, kind: IssueKind, issues: Issue[]): FindingGroup {
  return { key, kind, severity: issues[0].severity, issues, moved: issues.filter((i) => i.found_at.length).length };
}

export const useHealthStore = defineStore("health", () => {
  const cardStore = useCardStore();
  /** Root of the card being checked: the app's card (top bar). */
  const card = computed(() => cardStore.root);
  const report = ref<HealthReport | null>(null);
  /** Clean Up or Convert to 48 kHz changed the card since this report: it asks to check again. */
  const stale = ref(false);
  const checking = ref(false);
  const error = ref<string | null>(null);
  const progress = ref<HealthProgress | null>(null);
  /** Search over the findings and the unused list: every word must appear (case ignored). */
  const query = ref("");
  /** Sections whose folding differs from their default (projects open, the rest folded; all open while searching). */
  const toggled = ref<Set<string>>(new Set());
  let listening = false;

  const terms = computed(() => query.value.toLowerCase().split(/\s+/).filter(Boolean));
  const searching = computed(() => terms.value.length > 0);
  watch(query, () => (toggled.value = new Set()));
  const matches = (text: string) => terms.value.every((t) => text.includes(t));

  /** Findings matching the search; for a project, its name is searched too. */
  const issues = computed(() => {
    const all = report.value?.issues ?? [];
    if (!searching.value) return all;
    return all.filter((i) => matches([i.path, i.detail, i.project ?? "", ...i.places, ...i.found_at].join("\n").toLowerCase()));
  });

  /** Projects with something to fix, worst first. A project saved before 1.5.0 and nothing else is listed apart. */
  const projects = computed<ProjectFindings[]>(() => {
    const byProject = new Map<string, Issue[]>();
    for (const i of issues.value) {
      if (!i.project || !PROJECT_KINDS.has(i.kind)) continue;
      const list = byProject.get(i.project);
      if (list) list.push(i);
      else byProject.set(i.project, [i]);
    }
    const out: ProjectFindings[] = [];
    for (const [name, list] of byProject) {
      const groups = PROJECT_LINES.map((kind) => list.filter((i) => i.kind === kind))
        .filter((l) => l.length)
        .map((l) => group(`project:${name}:${l[0].kind}`, l[0].kind, l));
      if (!groups.length) continue;
      const severity = groups.map((g) => g.severity).sort((a, b) => RANK[a] - RANK[b])[0];
      out.push({ key: `project:${name}`, name, oldFormat: list.some((i) => i.kind === "old_format_project"), severity, groups });
    }
    return out.sort((a, b) => RANK[a.severity] - RANK[b.severity] || a.name.localeCompare(b.name));
  });

  /** Projects saved before 1.5.0 (all of them, also those with a card above). */
  const oldFormatProjects = computed(() => issues.value.filter((i) => i.kind === "old_format_project").map((i) => i.project ?? i.path));

  /** Findings about the card's files (presets, .elmulti, audio, junk), one group per kind, worst first. */
  const cardGroups = computed<FindingGroup[]>(() => {
    const byKind = new Map<IssueKind, Issue[]>();
    for (const i of issues.value) {
      if (PROJECT_KINDS.has(i.kind)) continue;
      const list = byKind.get(i.kind);
      if (list) list.push(i);
      else byKind.set(i.kind, [i]);
    }
    return [...byKind].map(([kind, list]) => group(`kind:${kind}`, kind, list)).sort((a, b) => RANK[a.severity] - RANK[b.severity]);
  });

  const unusedShown = computed(() => {
    const all = report.value?.unused ?? [];
    return searching.value ? all.filter((u) => matches(u.rel.toLowerCase())) : all;
  });
  /** Unused files summed by folder, biggest first. */
  const unusedFolders = computed<UnusedFolder[]>(() => {
    const byFolder = new Map<string, UnusedFolder>();
    for (const u of unusedShown.value) {
      const folder = unusedFolder(u.rel);
      let f = byFolder.get(folder);
      if (!f) byFolder.set(folder, (f = { key: `unused:${folder}`, folder, files: [], bytes: 0 }));
      f.files.push(u);
      f.bytes += u.size;
    }
    return [...byFolder.values()].sort((a, b) => b.bytes - a.bytes || a.folder.localeCompare(b.folder));
  });
  const unusedBytes = computed(() => unusedShown.value.reduce((n, u) => n + u.size, 0));

  /** A few sentences on the whole card, worst first (not affected by the search). */
  const summary = computed<{ severity: Severity; text: string }[]>(() => {
    const all = report.value?.issues ?? [];
    const projectsWith = (test: (i: Issue) => boolean) => [...new Set(all.filter((i) => i.project && test(i)).map((i) => i.project!))].sort();
    const names = (list: string[]) => (list.length <= 3 ? list.join(", ") : `${list.slice(0, 3).join(", ")}…`);
    const projectsText = (n: number) => (n === 1 ? "1 project" : `${n} projects`);
    const fileKinds = new Set<IssueKind>(["missing_project_sample", "unplayed_missing_project_sample", "missing_mapping_source"]);
    const out: { severity: Severity; text: string }[] = [];
    const unreadable = projectsWith((i) => ["unreadable_project", "incomplete_project", "unsupported_project"].includes(i.kind));
    if (unreadable.length) out.push({ severity: "error", text: `${projectsText(unreadable.length)} could not be read (${names(unreadable)}).` });
    const lost = projectsWith((i) => i.kind === "missing_project_sample" && !i.found_at.length);
    if (lost.length) out.push({ severity: "error", text: `${projectsText(lost.length)} ${lost.length === 1 ? "plays" : "play"} files that are nowhere on the card (${names(lost)}).` });
    const moved = projectsWith((i) => fileKinds.has(i.kind) && i.found_at.length > 0);
    if (moved.length)
      out.push({
        severity: all.some((i) => i.kind === "missing_project_sample" && i.found_at.length) ? "error" : "warning",
        text: `${projectsText(moved.length)} ${moved.length === 1 ? "points" : "point"} at files that were moved (${names(moved)}). Nothing is lost: a file of the same name is on the card, in another folder.`,
      });
    const unknown = projectsWith((i) => i.kind === "unknown_project_sound");
    if (unknown.length) out.push({ severity: "warning", text: `${projectsText(unknown.length)} ${unknown.length === 1 ? "has" : "have"} tracks pointing at a sound they no longer hold (${names(unknown)}).` });
    const cardErrors = all.filter((i) => !PROJECT_KINDS.has(i.kind) && i.severity === "error").length;
    if (cardErrors) out.push({ severity: "error", text: `${cardErrors} problem${cardErrors > 1 ? "s" : ""} with presets, multi-samples or audio files.` });
    if (!out.length) out.push({ severity: "info", text: "Every project, multi-sample and preset finds its files. Nothing needs fixing." });
    return out;
  });

  function defaultOpen(key: string) {
    if (searching.value) return !key.startsWith("unused:");
    return key.startsWith("project:") && key.split(":").length === 2;
  }
  function isOpen(key: string) {
    return defaultOpen(key) !== toggled.value.has(key);
  }
  function toggle(key: string) {
    const set = new Set(toggled.value);
    if (!set.delete(key)) set.add(key);
    toggled.value = set;
  }
  /** The sections "Expand all" acts on: projects and the card's file groups. */
  const sections = computed(() => [...projects.value.map((p) => p.key), ...cardGroups.value.map((g) => g.key)]);
  const allOpen = computed(() => sections.value.length > 0 && sections.value.every(isOpen));
  function toggleAll() {
    const open = !allOpen.value;
    const set = new Set(toggled.value);
    for (const k of sections.value) {
      if (open !== defaultOpen(k)) set.add(k);
      else set.delete(k);
    }
    toggled.value = set;
  }

  const percent = computed(() => {
    const p = progress.value;
    if (!p || p.total === 0) return 0;
    return Math.min(100, Math.round((p.done / p.total) * 100));
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onHealthProgress((p) => {
      progress.value = p;
    });
    await api.onHealthDone((d) => {
      checking.value = false;
      progress.value = null;
      if (d.kind === "finished") {
        report.value = d;
        stale.value = false;
        toggled.value = new Set();
      } else {
        report.value = null;
        error.value = d.message;
      }
    });
  }

  async function detect() {
    await ensureListeners();
    await cardStore.init();
  }

  /** A report is about one card: switching card drops it. */
  watch(card, () => {
    report.value = null;
    stale.value = false;
    error.value = null;
  });

  async function check() {
    if (!card.value || checking.value) return;
    await ensureListeners();
    void cardStore.refreshReadOnly();
    checking.value = true;
    error.value = null;
    progress.value = null;
    try {
      await api.startCardCheck(card.value);
    } catch (e) {
      checking.value = false;
      report.value = null;
      error.value = String(e);
    }
  }

  /** Called by the tools that change the card. */
  function markStale() {
    if (report.value) stale.value = true;
  }

  return {
    card, report, stale, checking, error, progress, percent, query, searching, issues, summary, projects, oldFormatProjects, cardGroups,
    unusedShown, unusedFolders, unusedBytes, detect, check, markStale, isOpen, toggle, allOpen, toggleAll,
  };
});
