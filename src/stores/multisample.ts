import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { Job } from "../types";
import { useCardStore } from "./card";
import { useGenerateStore } from "./generate";
import { useHealthStore } from "./health";
import { useSliceStore } from "./slice";

/** `summary`: a sliced multi-sample from the history. */
export type Step = "settings" | "render" | "slice" | "summary";

/** Where multi-samples go on the card. */
export const CARD_FOLDER = "User/Multi-sampled Instruments";
const CURRENT_KEY = "tontools.currentJob";

/** New Multi-sample: settings → render in the DAW → slice, over the jobs Tontools keeps (in progress, then history). */
export const useMultisampleStore = defineStore("multisample", () => {
  const settings = useGenerateStore();
  const slice = useSliceStore();
  const card = useCardStore();

  const jobs = ref<Job[]>([]);
  const inProgress = computed(() => jobs.value.filter((j) => !j.sliced));
  const history = computed(() => jobs.value.filter((j) => j.sliced));
  const job = ref<Job | null>(null);
  /** A job in progress taken back to Settings: saving replaces it. */
  const editing = ref<Job | null>(null);
  const step = ref<Step>("settings");
  /** The name typed in Settings, for the next job. */
  const name = ref("");
  const busy = ref(false);
  const error = ref<string | null>(null);
  /** A folder picked by hand, instead of the card. */
  const customParent = ref<string | null>(null);

  /** Where the slices go: the card's multi-sample folder, unless a folder was picked or the card is missing or locked. */
  const parentDir = computed(() => {
    if (customParent.value) return customParent.value;
    if (card.root && !card.readOnly) return `${card.root}/${CARD_FOLDER}`;
    return null;
  });
  const onCard = computed(() => !customParent.value && !!parentDir.value);

  async function init() {
    await Promise.all([settings.init(), card.init()]);
    await refresh();
    if (!job.value) {
      const saved = localStorage.getItem(CURRENT_KEY);
      const found = jobs.value.find((j) => j.id === saved);
      if (found) open(found);
    }
  }

  async function refresh() {
    try {
      jobs.value = await api.listJobs();
    } catch (e) {
      error.value = String(e);
    }
  }

  /** Opens a job where it was left: waiting for its render, or its summary once sliced. */
  function open(j: Job) {
    editing.value = null;
    job.value = j;
    localStorage.setItem(CURRENT_KEY, j.id);
    slice.usePlan(j.plan);
    slice.name = j.name;
    slice.wav = null;
    slice.error = null;
    slice.summary = null;
    error.value = null;
    step.value = j.sliced ? "summary" : "render";
  }

  /** A new multi-sample on the settings of `j`, its name to type again. */
  function reuse(j: Job) {
    startNew();
    if (settings.params) Object.assign(settings.params, j.plan.params);
    name.value = "";
  }

  /** Back to Settings for another multi-sample; the jobs in progress stay listed. */
  function startNew() {
    editing.value = null;
    job.value = null;
    localStorage.removeItem(CURRENT_KEY);
    slice.usePlan(null);
    slice.wav = null;
    error.value = null;
    step.value = "settings";
  }

  /** Takes the open job in progress back to Settings, with its settings and name. Saving makes a new MIDI
   * file and plan and drops the old ones; going forward without saving reopens it unchanged. */
  function editSettings() {
    const j = job.value;
    if (!j || j.sliced) return;
    startNew();
    editing.value = j;
    if (settings.params) Object.assign(settings.params, j.plan.params);
    name.value = j.name;
  }

  async function create() {
    if (!settings.params || busy.value) return;
    busy.value = true;
    error.value = null;
    try {
      const j = await api.createJob(settings.params, name.value);
      const replaced = editing.value;
      if (replaced) {
        try {
          await api.deleteJob(replaced.id);
        } catch {
          // stays listed: the user can delete it
        }
      }
      await refresh();
      name.value = "";
      open(j);
    } catch (e) {
      error.value = String(e);
    } finally {
      busy.value = false;
    }
  }

  async function remove(j: Job) {
    try {
      await api.deleteJob(j.id);
      if (job.value?.id === j.id) startNew();
      if (editing.value?.id === j.id) editing.value = null;
      await refresh();
    } catch (e) {
      error.value = String(e);
    }
  }

  async function startSlice() {
    if (!parentDir.value) return;
    await slice.start(parentDir.value);
  }

  // Once sliced, the job moves to the history with where it went.
  watch(
    () => slice.summary,
    async (summary) => {
      if (!summary || !job.value) return;
      if (onCard.value) useHealthStore().markStale();
      try {
        job.value = await api.markJobSliced(job.value.id, summary);
      } catch (e) {
        error.value = String(e);
      }
      localStorage.removeItem(CURRENT_KEY);
      await refresh();
    },
  );

  return { jobs, inProgress, history, reuse, editSettings, editing, job, step, name, busy, error, customParent, parentDir, onCard, init, refresh, open, startNew, create, remove, startSlice };
});
