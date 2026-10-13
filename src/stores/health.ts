import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import type { HealthProgress, HealthReport, IssueKind, SdCard } from "../types";

export const KIND_LABEL: Record<IssueKind, string> = {
  missing_project_sample: "Samples missing from projects",
  missing_mapping_source: "Multi-sample source files gone",
  missing_elmulti_sample: "Samples missing from .elmulti files",
  unreadable_elmulti: "Unreadable .elmulti files",
  unreadable_project: "Unreadable projects",
  unflushed_project_log: "Projects with unwritten changes",
  unreadable_wav: "Unreadable WAV files",
  not48k: "Not 48 kHz",
  junk_file: "Computer junk files",
  asd_file: "Ableton .asd files",
};

export const KIND_HINT: Record<IssueKind, string> = {
  missing_project_sample: "The project will play silence for these. Put the file back or reload the sound on the Tonverk.",
  missing_mapping_source: "The project still holds its own copy of the multi-sample, so it plays, but the .elmulti it came from is gone.",
  missing_elmulti_sample: "The multi-sample references a file that is not next to it. Those key zones will be silent.",
  unreadable_elmulti: "The file could not be parsed. Open it in Edit or fix it by hand.",
  unreadable_project: "The project database could not be read.",
  unflushed_project_log: "The device did not write out its last changes; the report may miss what they reference.",
  unreadable_wav: "Not a readable WAV file.",
  not48k: "Information only: sample libraries are often 44.1 kHz and play fine. Tontools' Slice needs 48 kHz renders.",
  junk_file: ".DS_Store, ._* and friends. Harmless for the Tonverk, safe to delete.",
  asd_file: "Analysis files Ableton Live writes next to samples. Safe to delete.",
};

export const useHealthStore = defineStore("health", () => {
  const cards = ref<SdCard[]>([]);
  const userDir = ref<string | null>(null);
  const report = ref<HealthReport | null>(null);
  const checking = ref(false);
  const error = ref<string | null>(null);
  const openKind = ref<IssueKind | null>(null);
  const deleteResult = ref<string | null>(null);
  const progress = ref<HealthProgress | null>(null);
  let listening = false;
  /** Resolves the pending check(), so deleteJunk can await the re-check. */
  let finish: (() => void) | null = null;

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
        openKind.value = null;
      } else {
        report.value = null;
        error.value = d.message;
      }
      finish?.();
      finish = null;
    });
  }

  const junkPaths = computed(() => report.value?.issues.filter((i) => i.kind === "junk_file" || i.kind === "asd_file").map((i) => i.path) ?? []);
  const junkBytes = computed(() => report.value?.issues.filter((i) => i.kind === "junk_file" || i.kind === "asd_file").reduce((s, i) => s + i.size, 0) ?? 0);

  async function detect() {
    await ensureListeners();
    try {
      cards.value = await api.detectSdCards();
      if (!userDir.value && cards.value.length === 1) userDir.value = cards.value[0].user_dir;
    } catch (e) {
      error.value = String(e);
    }
  }

  function setUserDir(dir: string) {
    userDir.value = dir;
    report.value = null;
    error.value = null;
    deleteResult.value = null;
  }

  async function check() {
    if (!userDir.value || checking.value) return;
    await ensureListeners();
    checking.value = true;
    error.value = null;
    deleteResult.value = null;
    progress.value = null;
    const done = new Promise<void>((resolve) => (finish = resolve));
    try {
      await api.startCardCheck(userDir.value);
      await done;
    } catch (e) {
      checking.value = false;
      report.value = null;
      error.value = String(e);
      finish = null;
    }
  }

  function issuesOf(kind: IssueKind) {
    return report.value?.issues.filter((i) => i.kind === kind) ?? [];
  }

  async function deleteJunk() {
    if (!userDir.value || !junkPaths.value.length) return;
    try {
      const [removed, failures] = await api.deleteJunk(userDir.value, junkPaths.value);
      deleteResult.value = `${removed} file(s) deleted${failures.length ? `, ${failures.length} skipped: ${failures[0]}` : ""}.`;
      await check();
    } catch (e) {
      error.value = String(e);
    }
  }

  return { cards, userDir, report, checking, error, openKind, deleteResult, progress, percent, junkPaths, junkBytes, detect, setUserDir, check, issuesOf, deleteJunk };
});
