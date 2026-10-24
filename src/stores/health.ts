import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { ConvertPlan, ConvertProgress, ConvertSummary, HealthProgress, HealthReport, IssueKind } from "../types";
import { useCardStore } from "./card";

export const KIND_LABEL: Record<IssueKind, string> = {
  missing_project_sample: "Samples missing from projects",
  missing_mapping_source: "Multi-sample source files gone",
  missing_elmulti_sample: "Samples missing from .elmulti files",
  unreadable_elmulti: "Unreadable .elmulti files",
  missing_preset_sample: "Samples missing from presets",
  unreadable_preset: "Unreadable presets",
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
  missing_preset_sample: "The preset references this file by its full path on the card. Put it back at that exact place, or load the preset on the Tonverk, point it at the sample again and save it.",
  unreadable_preset: "The .tvpst file could not be parsed.",
  unreadable_project: "The project database could not be read.",
  unflushed_project_log: "The device did not write out its last changes; the report may miss what they reference.",
  unreadable_wav: "Not a readable WAV file.",
  not48k: "The Tonverk prefers 48 kHz (these play, resampled on the fly). The ones nothing uses can be converted in place with Convert to 48 kHz.",
  junk_file: ".DS_Store, ._* and friends. Harmless for the Tonverk, safe to delete.",
  asd_file: "Analysis files Ableton Live writes next to samples. Safe to delete.",
};

export const useHealthStore = defineStore("health", () => {
  const cardStore = useCardStore();
  /** Root of the card being checked: the app's card (top bar). */
  const card = computed(() => cardStore.root);
  const report = ref<HealthReport | null>(null);
  const checking = ref(false);
  const error = ref<string | null>(null);
  const openKind = ref<IssueKind | null>(null);
  /** Outcome of the last junk deletion, shown after the re-check. */
  const deleteResult = ref<{ text: string; failed: boolean } | null>(null);
  const progress = ref<HealthProgress | null>(null);
  let listening = false;
  /** 48 kHz conversion of the unused WAV files: plan, run, outcome. */
  const convertPlan = ref<ConvertPlan | null>(null);
  const planning = ref(false);
  const converting = ref(false);
  const convertProgress = ref<ConvertProgress | null>(null);
  const convertResult = ref<ConvertSummary | null>(null);
  const convertPercent = computed(() => {
    const p = convertProgress.value;
    return p && p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
  });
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
    await api.onConvertProgress((p) => (convertProgress.value = p));
    await api.onConvertDone(async (d) => {
      converting.value = false;
      convertProgress.value = null;
      convertPlan.value = null;
      if (d.kind === "failed") {
        error.value = d.message;
        return;
      }
      await check(); // the converted files leave the "Not 48 kHz" list
      convertResult.value = d;
    });
  }

  /** Lists what a conversion would do and checks the free space, without writing anything. */
  async function prepareConvert() {
    if (!card.value || planning.value) return;
    planning.value = true;
    convertResult.value = null;
    error.value = null;
    try {
      convertPlan.value = await api.planConvert48k(card.value);
    } catch (e) {
      error.value = String(e);
    } finally {
      planning.value = false;
    }
  }

  async function startConvert() {
    if (!card.value || converting.value) return;
    await ensureListeners();
    converting.value = true;
    convertProgress.value = null;
    convertResult.value = null;
    error.value = null;
    try {
      await api.startConvert48k(card.value);
    } catch (e) {
      converting.value = false;
      error.value = String(e);
    }
  }

  function cancelConvert() {
    api.cancelConvert48k();
  }

  const junkPaths = computed(() => report.value?.issues.filter((i) => i.kind === "junk_file" || i.kind === "asd_file").map((i) => i.path) ?? []);
  const junkBytes = computed(() => report.value?.issues.filter((i) => i.kind === "junk_file" || i.kind === "asd_file").reduce((s, i) => s + i.size, 0) ?? 0);

  async function detect() {
    await ensureListeners();
    await cardStore.init();
  }

  /** A report is about one card: switching card drops it. */
  watch(card, () => {
    convertPlan.value = null;
    convertResult.value = null;
    report.value = null;
    error.value = null;
    deleteResult.value = null;
  });

  async function check() {
    if (!card.value || checking.value) return;
    await ensureListeners();
    void cardStore.refreshReadOnly();
    checking.value = true;
    error.value = null;
    deleteResult.value = null;
    convertPlan.value = null; // a new report makes the plan stale
    convertResult.value = null;
    progress.value = null;
    const done = new Promise<void>((resolve) => (finish = resolve));
    try {
      await api.startCardCheck(card.value);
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
    if (!card.value || !junkPaths.value.length) return;
    try {
      const [removed, failures] = await api.deleteJunk(card.value, junkPaths.value);
      await check(); // clears the previous outcome, so it is set afterwards
      deleteResult.value = {
        text: `${removed} file(s) deleted${failures.length ? `, ${failures.length} could not be: ${failures[0]}` : ""}.`,
        failed: failures.length > 0,
      };
    } catch (e) {
      error.value = String(e);
    }
  }

  return { convertPlan, planning, converting, convertProgress, convertResult, convertPercent, prepareConvert, startConvert, cancelConvert, card, report, checking, error, openKind, deleteResult, progress, percent, junkPaths, junkBytes, detect, check, issuesOf, deleteJunk };
});
