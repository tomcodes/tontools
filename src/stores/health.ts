import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { HealthProgress, HealthReport, Issue, IssueKind } from "../types";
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
  unsupported_project: "Projects in an unknown format",
  unflushed_project_log: "Projects with unwritten changes",
  old_format_project: "Projects saved before firmware 1.5.0",
  unreadable_wav: "Unreadable WAV files",
  not48k: "Not 48 kHz",
  junk_file: "Computer junk files",
  asd_file: "Ableton .asd files",
};

export const KIND_HINT: Record<IssueKind, string> = {
  missing_project_sample:
    "The project will play silence for these. Put the file back or reload the sound on the Tonverk. The pattern and track come from each pattern's sound settings, read the way Tontools understands them (Elektron does not document this). The Tonverk may give other counts: it seems to count a missing wavetable as a missing sample too.",
  unplayed_missing_project_sample:
    "Still in the project's sample or wavetable pool, but no track's sound uses them, so nothing goes silent. The Tonverk still reports them as missing: unload them from the pool on the device to clear the message. Sample locks on sequencer steps are not read, so check those patterns before unloading.",
  missing_mapping_source: "The project still holds its own copy of the multi-sample, so it plays, but the .elmulti it came from is gone.",
  missing_elmulti_sample: "The multi-sample references a file that is not next to it. Those key zones will be silent.",
  unreadable_elmulti: "The file could not be parsed. Open it in Edit or fix it by hand.",
  missing_preset_sample: "The preset references this file by its full path on the card. Put it back at that exact place, or load the preset on the Tonverk, point it at the sample again and save it.",
  unreadable_preset: "The .tvpst file could not be parsed.",
  unreadable_project: "The project database could not be read.",
  unsupported_project:
    "Saved by a Tonverk firmware this version of Tontools does not know yet: the files it uses could not be checked, and the unused list may include some of them. Look for a newer Tontools.",
  unknown_project_sound:
    "The track's sound points at a pool slot or instrument the project no longer has, so it most likely plays nothing. Load a sound on that track on the Tonverk. Read from each pattern's sound settings the way Tontools understands them (Elektron does not document this), for projects saved by firmware 1.5.0 or later.",
  old_format_project:
    "The first time firmware 1.5.0 opens one of these projects, it converts it to its new format for good: there is no way back to an older firmware. Back up the card before opening them on 1.5.0. Nothing to do if the Tonverk is still on an older firmware.",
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
  /** The finding groups unfolded, any number at once. */
  const openKinds = ref<Set<IssueKind>>(new Set());
  const progress = ref<HealthProgress | null>(null);
  /** Search over the findings and the unused list: every word must appear (case ignored). */
  const query = ref("");
  /** Groups the user folded during the current search (they all open while searching). */
  const closedWhileSearching = ref<Set<IssueKind>>(new Set());
  let listening = false;

  const terms = computed(() => query.value.toLowerCase().split(/\s+/).filter(Boolean));
  const searching = computed(() => terms.value.length > 0);
  watch(query, () => (closedWhileSearching.value = new Set()));

  /** The text a finding is searched in: path, detail (project, .elmulti or preset), places, same-name files. */
  const haystacks = computed(() => {
    const m = new Map<Issue, string>();
    for (const i of report.value?.issues ?? []) m.set(i, [i.path, i.detail, ...i.places, ...i.found_at].join("\n").toLowerCase());
    return m;
  });
  const matches = (text: string) => terms.value.every((t) => text.includes(t));

  /** Findings matching the search, by kind. */
  const shown = computed(() => {
    const out = new Map<IssueKind, Issue[]>();
    for (const i of report.value?.issues ?? []) {
      if (searching.value && !matches(haystacks.value.get(i) ?? "")) continue;
      const list = out.get(i.kind);
      if (list) list.push(i);
      else out.set(i.kind, [i]);
    }
    return out;
  });
  /** The groups to list: every kind, or while searching those with a match. */
  const kinds = computed(() => (report.value?.by_kind ?? []).filter((k) => !searching.value || shown.value.has(k.kind)));
  const unusedShown = computed(() => {
    const all = report.value?.unused ?? [];
    return searching.value ? all.filter((u) => matches(u.rel.toLowerCase())) : all;
  });

  function isOpen(kind: IssueKind) {
    return searching.value ? !closedWhileSearching.value.has(kind) : openKinds.value.has(kind);
  }
  function toggle(kind: IssueKind) {
    const set = new Set(searching.value ? closedWhileSearching.value : openKinds.value);
    if (!set.delete(kind)) set.add(kind);
    if (searching.value) closedWhileSearching.value = set;
    else openKinds.value = set;
  }
  const allOpen = computed(() => kinds.value.length > 0 && kinds.value.every((k) => isOpen(k.kind)));
  function toggleAll() {
    const all = kinds.value.map((k) => k.kind);
    if (searching.value) closedWhileSearching.value = allOpen.value ? new Set(all) : new Set();
    else openKinds.value = allOpen.value ? new Set() : new Set(all);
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
        openKinds.value = new Set();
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
    return shown.value.get(kind) ?? [];
  }

  return {
    card, report, stale, checking, error, progress, percent, query, searching, kinds, unusedShown,
    detect, check, markStale, issuesOf, isOpen, toggle, allOpen, toggleAll,
  };
});
