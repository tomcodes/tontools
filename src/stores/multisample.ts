import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { FoundRender, Job, RenderCandidate } from "../types";
import { useCardStore } from "./card";
import { useGenerateStore } from "./generate";
import { useSliceStore } from "./slice";

/** `summary`: a sliced multi-sample from the history. */
export type Step = "settings" | "render" | "slice" | "summary";

/** Where multi-samples go on the card. */
export const CARD_FOLDER = "User/Multi-sampled Instruments";
const CURRENT_KEY = "tontools.currentJob";
/** The folder the DAW exports to, watched for the render. */
const EXPORT_DIR_KEY = "tontools.exportDir";
/** How often the export folder is looked at while waiting for a render. */
const WATCH_MS = 2000;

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

  // The DAW's export folder: while the open job waits for its render, it is looked at every WATCH_MS and
  // the render found there is opened in Slice (render_watch.rs says which file counts as the render).
  const exportDir = ref<string | null>(localStorage.getItem(EXPORT_DIR_KEY));
  watch(exportDir, (v) => (v ? localStorage.setItem(EXPORT_DIR_KEY, v) : localStorage.removeItem(EXPORT_DIR_KEY)));
  const watchError = ref<string | null>(null);
  /** The render last opened from the export folder (path, time written), never opened again unchanged. */
  const pickedUp = ref<FoundRender | null>(null);
  let lastPicked = "";
  const watching = computed(
    () => !!exportDir.value && !!job.value && (step.value === "render" || step.value === "slice") && !slice.wav && !slice.running && !slice.summary,
  );
  let timer: ReturnType<typeof setInterval> | null = null;
  watch(
    watching,
    (on) => {
      if (on && !timer) {
        timer = setInterval(lookForRender, WATCH_MS);
        lookForRender();
      } else if (!on && timer) {
        clearInterval(timer);
        timer = null;
      }
    },
    { immediate: true },
  );

  /** The WAVs of the export folder, newest first, each with why it is or is not the render (shown in Slice). */
  const renders = ref<RenderCandidate[]>([]);
  /** The last note-off of the open job: a render must last at least this long. */
  const minRenderSecs = computed(() => {
    const slots = job.value?.plan.slots;
    const last = slots?.[slots.length - 1];
    return last ? last.start + last.note_len : 0;
  });

  /** Lists the export folder's WAVs again; returns the render among them, if any. */
  async function listRenders(): Promise<RenderCandidate | null> {
    const j = job.value;
    const dir = exportDir.value;
    if (!j || !dir) {
      renders.value = [];
      return null;
    }
    const list = await api.listRenders(dir, j.sliced?.at ?? j.created, minRenderSecs.value);
    if (job.value?.id !== j.id || exportDir.value !== dir) return null;
    renders.value = list;
    return list.find((c) => c.verdict === "render") ?? null;
  }

  async function lookForRender() {
    const j = job.value;
    if (!watching.value || !j) return;
    try {
      const c = await listRenders();
      watchError.value = null;
      if (!c || !watching.value || job.value?.id !== j.id) return;
      const key = `${c.path}|${c.modified}`;
      if (key === lastPicked) return;
      lastPicked = key;
      pickedUp.value = { path: c.path, modified: c.modified, duration_secs: c.duration_secs ?? 0, sample_rate: c.sample_rate ?? 0 };
      step.value = "slice";
      await slice.loadWav(c.path);
    } catch (e) {
      watchError.value = String(e);
    }
  }
  /** Slice shows the folder's WAVs even once one is loaded (the watch has stopped): listed on arriving there. */
  watch([step, exportDir, () => job.value?.id], ([s]) => {
    if (s === "slice") listRenders().catch((e) => (watchError.value = String(e)));
    else renders.value = [];
  });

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
    pickedUp.value = null;
    lastPicked = "";
    renders.value = [];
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
      try {
        job.value = await api.markJobSliced(job.value.id, summary);
      } catch (e) {
        error.value = String(e);
      }
      localStorage.removeItem(CURRENT_KEY);
      await refresh();
    },
  );

  return { jobs, inProgress, history, reuse, editSettings, editing, job, step, name, busy, error, customParent, parentDir, onCard, exportDir, watching, watchError, pickedUp, renders, minRenderSecs, listRenders, init, refresh, open, startNew, create, remove, startSlice };
});
