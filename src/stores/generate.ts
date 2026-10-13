import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { Plan, PlanParams, Preset } from "../types";

const LAST_PARAMS_DEBOUNCE_MS = 500;

export const useGenerateStore = defineStore("generate", () => {
  const params = ref<PlanParams | null>(null);
  const plan = ref<Plan | null>(null);
  const error = ref<string | null>(null);
  const baseName = ref("tonverk");
  const lastOutput = ref<{ midi: string; plan: string } | null>(null);
  const busy = ref(false);

  const presets = ref<Preset[]>([]);
  const presetError = ref<string | null>(null);
  /** Name of the preset the current params were loaded from, or "" once they differ. */
  const selectedPreset = ref("");
  const presetName = ref("");

  const selectedIsBuiltin = computed(() => presets.value.find((p) => p.name === selectedPreset.value)?.builtin ?? false);

  async function init() {
    if (params.value) return;
    const [last, defaults] = await Promise.all([api.loadLastParams().catch(() => null), api.defaultParams()]);
    params.value = last ?? defaults;
    await refreshPresets();
    markSelected();
  }

  async function refreshPresets() {
    try {
      presets.value = await api.listPresets();
      presetError.value = null;
    } catch (e) {
      presetError.value = String(e);
    }
  }

  function sameParams(a: PlanParams, b: PlanParams): boolean {
    return (Object.keys(a) as (keyof PlanParams)[]).every((k) => a[k] === b[k]);
  }

  /** Points the selector at the preset matching the current params, if any. */
  function markSelected() {
    if (!params.value) return;
    const match = presets.value.find((p) => sameParams(p.params, params.value!));
    selectedPreset.value = match?.name ?? "";
  }

  async function recompute() {
    if (!params.value) return;
    try {
      plan.value = await api.computePlan(params.value);
      error.value = null;
    } catch (e) {
      plan.value = null;
      error.value = String(e);
    }
  }

  let lastParamsTimer: ReturnType<typeof setTimeout> | null = null;
  function persistLastParams() {
    if (lastParamsTimer) clearTimeout(lastParamsTimer);
    lastParamsTimer = setTimeout(() => {
      if (params.value) api.saveLastParams(params.value).catch(() => {});
    }, LAST_PARAMS_DEBOUNCE_MS);
  }

  watch(
    params,
    () => {
      recompute();
      markSelected();
      persistLastParams();
    },
    { deep: true },
  );

  function applyPreset(name: string) {
    const preset = presets.value.find((p) => p.name === name);
    if (!preset) return;
    params.value = { ...preset.params };
    selectedPreset.value = name;
    if (!preset.builtin) presetName.value = name;
  }

  async function savePreset() {
    if (!params.value) return;
    const name = presetName.value.trim();
    try {
      presets.value = await api.savePreset(name, params.value);
      presetError.value = null;
      selectedPreset.value = name;
    } catch (e) {
      presetError.value = String(e);
    }
  }

  async function deletePreset(name: string) {
    try {
      presets.value = await api.deletePreset(name);
      presetError.value = null;
      markSelected();
    } catch (e) {
      presetError.value = String(e);
    }
  }

  async function generate(dir: string) {
    if (!params.value) return;
    busy.value = true;
    try {
      const out = await api.generateFiles(params.value, dir, baseName.value);
      lastOutput.value = { midi: out.midi_path, plan: out.plan_path };
      error.value = null;
    } catch (e) {
      error.value = String(e);
    } finally {
      busy.value = false;
    }
  }

  return {
    params,
    plan,
    error,
    baseName,
    lastOutput,
    busy,
    presets,
    presetError,
    selectedPreset,
    selectedIsBuiltin,
    presetName,
    init,
    applyPreset,
    savePreset,
    deletePreset,
    generate,
  };
});
