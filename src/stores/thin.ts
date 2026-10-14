import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { thinApi } from "../api";
import type { ThinLevel, ThinOptions, ThinPlan, ThinProgress, ThinSource, ThinSummary } from "../types";

export const CUSTOM = "Custom";

export const useThinStore = defineStore("thin", () => {
  const levels = ref<ThinLevel[]>([]);
  const source = ref<ThinSource | null>(null);
  const plan = ref<ThinPlan | null>(null);
  /** Name of the chosen level, or `CUSTOM`. */
  const level = ref<string>(CUSTOM);
  const step = ref(6);
  const layers = ref(4);
  const parent = ref<string | null>(null);
  const name = ref("");
  const running = ref(false);
  const progress = ref<ThinProgress | null>(null);
  const summary = ref<ThinSummary | null>(null);
  const error = ref<string | null>(null);
  let listening = false;

  const clamp = (v: number) => (Number.isFinite(v) ? Math.max(1, Math.round(v)) : 1);
  const options = computed<ThinOptions>(() => ({ step: clamp(step.value), layers: clamp(layers.value) }));
  const percent = computed(() => {
    const p = progress.value;
    if (!p || p.total === 0) return 0;
    return Math.min(100, Math.round((p.done / p.total) * 100));
  });
  /** A level lighter than the source: anything finer is greyed out. */
  function reachable(l: ThinLevel) {
    const s = source.value;
    return !!s && l.step >= s.step && l.layers <= s.layers && !(l.step === s.step && l.layers === s.layers);
  }
  const ratio = computed(() => (source.value && plan.value && plan.value.bytes > 0 ? source.value.bytes / plan.value.bytes : 0));

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await thinApi.onProgress((p) => {
      progress.value = p;
    });
    await thinApi.onDone((d) => {
      running.value = false;
      progress.value = null;
      if (d.kind === "finished") summary.value = d;
      else error.value = d.message;
    });
  }

  async function init() {
    await ensureListeners();
    if (!levels.value.length) {
      try {
        levels.value = await thinApi.levels();
      } catch (e) {
        error.value = String(e);
      }
    }
  }

  async function load(path: string) {
    error.value = null;
    summary.value = null;
    plan.value = null;
    try {
      source.value = await thinApi.inspect(path);
      parent.value = parentOf(source.value.dir);
      // Default to the first level that actually reduces the source, else custom.
      const first = levels.value.find(reachable);
      if (first) selectLevel(first.name);
      else {
        level.value = CUSTOM;
        step.value = source.value.step || 1;
        layers.value = source.value.layers;
      }
      await refresh();
    } catch (e) {
      source.value = null;
      error.value = String(e);
    }
  }

  function parentOf(dir: string) {
    const i = Math.max(dir.lastIndexOf("/"), dir.lastIndexOf("\\"));
    return i > 0 ? dir.slice(0, i) : dir;
  }

  function selectLevel(n: string) {
    level.value = n;
    const l = levels.value.find((x) => x.name === n);
    if (l) {
      step.value = l.step;
      layers.value = l.layers;
    }
    if (source.value) name.value = `${source.value.name}_${n === CUSTOM ? "Thin" : n}`;
  }

  function setCustom() {
    level.value = CUSTOM;
    if (source.value && !name.value) name.value = `${source.value.name}_Thin`;
  }

  async function refresh() {
    if (!source.value) return;
    try {
      plan.value = await thinApi.plan(source.value.path, options.value);
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
  }

  watch(options, () => {
    // Editing the numbers by hand leaves the ladder.
    const l = levels.value.find((x) => x.name === level.value);
    if (l && (l.step !== options.value.step || l.layers !== options.value.layers)) level.value = CUSTOM;
    void refresh();
  });

  async function start() {
    if (!source.value || !parent.value || running.value) return;
    await ensureListeners();
    running.value = true;
    error.value = null;
    summary.value = null;
    progress.value = null;
    try {
      await thinApi.start(source.value.path, options.value, parent.value, name.value);
    } catch (e) {
      running.value = false;
      error.value = String(e);
    }
  }

  return { levels, source, plan, level, step, layers, parent, name, running, progress, summary, error, options, percent, ratio, reachable, init, load, selectLevel, setCustom, refresh, start };
});
