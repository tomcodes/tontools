import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { normalizeApi } from "../api";
import type { NormalizeMode, NormalizeOptions, NormalizePlan, NormalizeProgress, NormalizeSource, NormalizeSummary } from "../types";

/** The mode and target, shared with the Normalize option of New Multi-sample. */
const SETTINGS_KEY = "tontools.normalize";
export const DEFAULT_TARGET_DB = -0.3;

export const useNormalizeStore = defineStore("normalize", () => {
  const saved = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}");
  const mode = ref<NormalizeMode>(saved.mode === "whole" ? "whole" : "per_layer");
  const targetDb = ref<number>(typeof saved.target_db === "number" ? saved.target_db : DEFAULT_TARGET_DB);
  const options = computed<NormalizeOptions>(() => ({
    mode: mode.value,
    target_db: Number.isFinite(targetDb.value) ? Math.min(0, targetDb.value) : DEFAULT_TARGET_DB,
  }));
  watch(options, (o) => localStorage.setItem(SETTINGS_KEY, JSON.stringify(o)));

  const source = ref<NormalizeSource | null>(null);
  const plan = ref<NormalizePlan | null>(null);
  const output = ref<"new_folder" | "in_place">("new_folder");
  const parent = ref<string | null>(null);
  const name = ref("");
  const measuring = ref(false);
  const running = ref(false);
  const progress = ref<NormalizeProgress | null>(null);
  const summary = ref<NormalizeSummary | null>(null);
  const error = ref<string | null>(null);
  let listening = false;

  const percent = computed(() => {
    const p = progress.value;
    return p && p.total > 0 ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await normalizeApi.onProgress((p) => {
      if (measuring.value || running.value) progress.value = p;
    });
    await normalizeApi.onDone((d) => {
      running.value = false;
      progress.value = null;
      if (d.kind === "failed") error.value = d.message;
      else summary.value = d;
    });
  }

  function parentOf(dir: string) {
    const i = Math.max(dir.lastIndexOf("/"), dir.lastIndexOf("\\"));
    return i > 0 ? dir.slice(0, i) : dir;
  }

  async function load(path: string) {
    await ensureListeners();
    measuring.value = true;
    progress.value = null;
    error.value = null;
    source.value = null;
    plan.value = null;
    try {
      source.value = await normalizeApi.inspect(path);
      summary.value = null;
      parent.value = parentOf(source.value.dir);
      name.value = `${source.value.name} NORM`;
      await refresh();
    } catch (e) {
      source.value = null;
      plan.value = null;
      error.value = String(e);
    } finally {
      measuring.value = false;
      progress.value = null;
    }
  }

  async function refresh() {
    if (!source.value) return;
    try {
      plan.value = await normalizeApi.plan(source.value, options.value);
    } catch (e) {
      error.value = String(e);
    }
  }
  watch(options, () => void refresh());

  async function start() {
    if (!source.value || running.value) return;
    if (output.value === "new_folder" && (!parent.value || !name.value.trim())) return;
    await ensureListeners();
    running.value = true;
    error.value = null;
    summary.value = null;
    progress.value = null;
    try {
      await normalizeApi.start(
        source.value.path,
        options.value,
        output.value === "in_place" ? { kind: "in_place" } : { kind: "new_folder", parent: parent.value!, name: name.value },
      );
    } catch (e) {
      running.value = false;
      error.value = String(e);
    }
  }

  return { mode, targetDb, options, source, plan, output, parent, name, measuring, running, progress, percent, summary, error, load, refresh, start };
});
