import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { ConvertPlan, ConvertProgress, ConvertSummary } from "../types";
import { useCardStore } from "./card";
import { screen } from "../nav";

/** Convert to 48 kHz: plan (what and how much room), run (copies, check, swap), outcome. */
export const useConvertStore = defineStore("convert", () => {
  const cardStore = useCardStore();
  const card = computed(() => cardStore.root);
  const plan = ref<ConvertPlan | null>(null);
  const planning = ref(false);
  const converting = ref(false);
  const progress = ref<ConvertProgress | null>(null);
  const result = ref<ConvertSummary | null>(null);
  const error = ref<string | null>(null);
  let listening = false;

  const percent = computed(() => {
    const p = progress.value;
    return p && p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
  });
  /** Cancel works until the originals start being replaced. */
  const cancellable = computed(() => ["Converting", "Checking the copies"].includes(progress.value?.phase ?? "Converting"));
  const canConvert = computed(() => {
    const p = plan.value;
    return !!p && p.candidates.length > 0 && p.enough_space && !p.read_only && !p.blockers.length && !converting.value;
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onConvertProgress((p) => (progress.value = p));
    await api.onConvertDone(async (d) => {
      converting.value = false;
      progress.value = null;
      if (d.kind === "failed") {
        error.value = d.message;
        return;
      }
      result.value = d;
      await prepare(true); // what is left, after the run
    });
  }

  /** On opening the view: plans for the card unless a plan or a run is already there. */
  async function detect() {
    await ensureListeners();
    await cardStore.init();
    if (!plan.value && !converting.value && !planning.value) await prepare();
  }

  watch(card, () => {
    plan.value = null;
    result.value = null;
    error.value = null;
    if (!converting.value) void prepare();
  });

  /** The card changed on disk: the plan is made again while the tool is on screen and nothing runs. */
  watch(
    () => cardStore.indexChanged,
    (ch) => {
      if (ch && ch.root === card.value && screen.value === "convert_48k" && !converting.value) void prepare(true);
    },
  );

  /** Lists what a conversion would do and checks the free space, without writing anything. */
  async function prepare(keepResult = false) {
    const root = card.value;
    if (!root || planning.value) return;
    planning.value = true;
    if (!keepResult) result.value = null;
    error.value = null;
    try {
      const p = await api.planConvert48k(root);
      if (card.value === root) plan.value = p;
    } catch (e) {
      plan.value = null;
      error.value = String(e);
    } finally {
      planning.value = false;
    }
  }

  async function start() {
    if (!card.value || !canConvert.value) return;
    await ensureListeners();
    converting.value = true;
    progress.value = null;
    result.value = null;
    error.value = null;
    try {
      await api.startConvert48k(card.value);
    } catch (e) {
      converting.value = false;
      error.value = String(e);
    }
  }

  function cancel() {
    api.cancelConvert48k();
  }

  return { card, plan, planning, converting, progress, result, error, percent, cancellable, canConvert, detect, prepare, start, cancel };
});
