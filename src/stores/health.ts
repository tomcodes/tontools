import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { HealthProgress, HealthReport, IssueKind } from "../types";
import { useCardStore } from "./card";

export const KIND_LABEL: Record<IssueKind, string> = {
  missing_project_sample: "Samples and wavetables missing from projects",
  missing_mapping_source: "Multi-sample source files gone",
  missing_elmulti_sample: "Samples missing from .elmulti files",
  unreadable_elmulti: "Unreadable .elmulti files",
  missing_preset_sample: "Samples missing from presets",
  unreadable_preset: "Unreadable presets",
  unreadable_project: "Unreadable projects",
  unsupported_project: "Projects in an unknown format",
  unflushed_project_log: "Projects with unwritten changes",
  unreadable_wav: "Unreadable WAV files",
  not48k: "Not 48 kHz",
  junk_file: "Computer junk files",
  asd_file: "Ableton .asd files",
};

export const KIND_HINT: Record<IssueKind, string> = {
  missing_project_sample:
    "The project will play silence for these. Put the file back or reload the sound on the Tonverk. The pattern and track come from each pattern's sound settings, read the way Tontools understands them (Elektron does not document this).",
  missing_mapping_source: "The project still holds its own copy of the multi-sample, so it plays, but the .elmulti it came from is gone.",
  missing_elmulti_sample: "The multi-sample references a file that is not next to it. Those key zones will be silent.",
  unreadable_elmulti: "The file could not be parsed. Open it in Edit or fix it by hand.",
  missing_preset_sample: "The preset references this file by its full path on the card. Put it back at that exact place, or load the preset on the Tonverk, point it at the sample again and save it.",
  unreadable_preset: "The .tvpst file could not be parsed.",
  unreadable_project: "The project database could not be read.",
  unsupported_project:
    "Saved by a Tonverk firmware this version of Tontools does not know yet: the files it uses could not be checked, and the unused list may include some of them. Look for a newer Tontools.",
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
  /** Clean Up or Convert to 48 kHz changed the card since this report: it asks to check again. */
  const stale = ref(false);
  const checking = ref(false);
  const error = ref<string | null>(null);
  const openKind = ref<IssueKind | null>(null);
  const progress = ref<HealthProgress | null>(null);
  let listening = false;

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
        openKind.value = null;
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

  function issuesOf(kind: IssueKind) {
    return report.value?.issues.filter((i) => i.kind === kind) ?? [];
  }

  return { card, report, stale, checking, error, openKind, progress, percent, detect, check, markStale, issuesOf };
});
