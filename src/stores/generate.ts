import { defineStore } from "pinia";
import { ref, watch } from "vue";
import { api } from "../api";
import type { Plan, PlanParams } from "../types";

export const useGenerateStore = defineStore("generate", () => {
  const params = ref<PlanParams | null>(null);
  const plan = ref<Plan | null>(null);
  const error = ref<string | null>(null);
  const baseName = ref("tonverk");
  const lastOutput = ref<{ midi: string; plan: string } | null>(null);
  const busy = ref(false);

  async function init() {
    if (params.value) return;
    params.value = await api.defaultParams();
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

  watch(params, recompute, { deep: true });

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

  return { params, plan, error, baseName, lastOutput, busy, init, generate };
});
