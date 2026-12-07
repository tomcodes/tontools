import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import { useNormalizeStore } from "./normalize";
import type { NormalizeProgress, Plan, SliceSummary, SlotResult, SlotStatus, WavInfo } from "../types";

const NORMALIZE_KEY = "tontools.sliceNormalize";

export const useSliceStore = defineStore("slice", () => {
  const plan = ref<Plan | null>(null);
  const wav = ref<WavInfo | null>(null);
  const name = ref("");
  const error = ref<string | null>(null);
  const running = ref(false);
  const results = ref<Map<number, SlotResult>>(new Map());
  const summary = ref<SliceSummary | null>(null);
  /** The Normalize option: the samples brought up once sliced, with Normalize's mode and target. */
  const normalize = ref(localStorage.getItem(NORMALIZE_KEY) === "1");
  watch(normalize, (n) => localStorage.setItem(NORMALIZE_KEY, n ? "1" : "0"));
  const normalizing = ref<NormalizeProgress | null>(null);
  let listening = false;

  const safeName = computed(() => {
    const cleaned = name.value.trim().replace(/\s+/g, "_").replace(/[^\p{L}\p{N}_.-]/gu, "");
    return cleaned || "Instrument";
  });
  const done = computed(() => results.value.size);
  const total = computed(() => plan.value?.sample_count ?? 0);
  const ready = computed(() => !!plan.value && !!wav.value && !running.value);

  // Render length checks. A DAW (Live at least) sizes the imported clip to the last note-off rounded up to the
  // bar, so a render is usually shorter than plan.total_secs without losing any note.
  const lastSlot = computed(() => plan.value?.slots[plan.value.slots.length - 1] ?? null);
  const lastNoteOff = computed(() => (lastSlot.value ? lastSlot.value.start + lastSlot.value.note_len : 0));
  const lastSlotEnd = computed(() => (lastSlot.value ? lastNoteOff.value + lastSlot.value.release : 0));
  const renderCheck = computed<{ level: "err" | "warn"; text: string } | null>(() => {
    if (!plan.value || !wav.value) return null;
    const d = wav.value.duration_secs;
    if (d < lastNoteOff.value) {
      const missing = plan.value.slots.filter((s) => s.start + s.note_len > d).length;
      return { level: "err", text: `The render stops before the last note-off: ${missing} slot(s) are cut or missing.` };
    }
    if (d < lastSlotEnd.value) {
      const short = (lastSlotEnd.value - d).toFixed(1);
      return { level: "warn", text: `The render stops ${short} s before the end of the last release. Only the last sample's tail is shortened.` };
    }
    return null;
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onSliceProgress((r) => {
      const next = new Map(results.value);
      next.set(r.index, r);
      results.value = next;
    });
    await api.onSliceNormalizeProgress((p) => {
      normalizing.value = p;
    });
    await api.onSliceDone((d) => {
      running.value = false;
      normalizing.value = null;
      if (d.kind === "finished") summary.value = d;
      else error.value = d.message;
    });
  }

  function usePlan(p: Plan | null) {
    plan.value = p;
    results.value = new Map();
    summary.value = null;
  }

  async function loadWav(path: string) {
    try {
      wav.value = await api.inspectWav(path);
      error.value = null;
    } catch (e) {
      wav.value = null;
      error.value = String(e);
    }
  }

  async function start(parentDir: string) {
    if (!plan.value || !wav.value) return;
    await ensureListeners();
    results.value = new Map();
    summary.value = null;
    error.value = null;
    running.value = true;
    normalizing.value = null;
    try {
      await api.startSlice(plan.value, wav.value.path, parentDir, name.value, normalize.value ? useNormalizeStore().options : null);
    } catch (e) {
      running.value = false;
      error.value = String(e);
    }
  }

  function statusOf(index: number): SlotStatus {
    return results.value.get(index)?.status ?? "pending";
  }

  function play(index: number) {
    const r = results.value.get(index);
    if (!r?.file || !summary.value) return;
    api.playSample(`${summary.value.out_dir}/${r.file}`);
  }

  return {
    plan, wav, name, safeName, error, running, results, summary, normalize, normalizing, done, total, ready, renderCheck,
    usePlan, loadWav, start, statusOf, play,
  };
});
