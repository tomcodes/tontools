import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import type { Plan, SliceSummary, SlotResult, SlotStatus, WavInfo } from "../types";

export const useSliceStore = defineStore("slice", () => {
  const plan = ref<Plan | null>(null);
  const planPath = ref<string | null>(null);
  const wav = ref<WavInfo | null>(null);
  const name = ref("");
  const error = ref<string | null>(null);
  const running = ref(false);
  const results = ref<Map<number, SlotResult>>(new Map());
  const summary = ref<SliceSummary | null>(null);
  let listening = false;

  const safeName = computed(() => {
    const cleaned = name.value.trim().replace(/\s+/g, "_").replace(/[^\p{L}\p{N}_.-]/gu, "");
    return cleaned || "Instrument";
  });
  const done = computed(() => results.value.size);
  const total = computed(() => plan.value?.sample_count ?? 0);
  const ready = computed(() => !!plan.value && !!wav.value && !running.value);

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onSliceProgress((r) => {
      const next = new Map(results.value);
      next.set(r.index, r);
      results.value = next;
    });
    await api.onSliceDone((d) => {
      running.value = false;
      if (d.kind === "finished") summary.value = d;
      else error.value = d.message;
    });
  }

  async function loadPlan(path: string) {
    try {
      plan.value = await api.loadPlan(path);
      planPath.value = path;
      results.value = new Map();
      summary.value = null;
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
  }

  function usePlan(p: Plan) {
    plan.value = p;
    planPath.value = null;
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
    try {
      await api.startSlice(plan.value, wav.value.path, parentDir, name.value);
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
    plan, planPath, wav, name, safeName, error, running, results, summary, done, total, ready,
    loadPlan, usePlan, loadWav, start, statusOf, play,
  };
});
