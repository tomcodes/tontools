import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../api";
import type { ShareFile, SharePlan, ShareProgress, ShareProject, ShareSummary } from "../types";
import { useCardStore } from "./card";
import { screen } from "../nav";

/** Kept between launches: whether factory files go into the zip. */
const FACTORY_KEY = "tontools.shareFactory";

/** Share Projects: the card's projects, the ones picked, the zip of them and the files they use. */
export const useShareStore = defineStore("share", () => {
  const cardStore = useCardStore();
  const card = computed(() => cardStore.root);
  const plan = shallowRef<SharePlan | null>(null);
  const loading = ref(false);
  const writing = ref(false);
  const progress = ref<ShareProgress | null>(null);
  const result = ref<ShareSummary | null>(null);
  const error = ref<string | null>(null);
  /** Project folder names picked. */
  const picked = ref(new Set<string>());
  const includeFactory = ref(localStorage.getItem(FACTORY_KEY) === "1");
  watch(includeFactory, (v) => localStorage.setItem(FACTORY_KEY, v ? "1" : "0"));
  let listening = false;

  const percent = computed(() => {
    const p = progress.value;
    return p && p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
  });

  const chosen = computed<ShareProject[]>(() => (plan.value?.projects ?? []).filter((p) => picked.value.has(p.name) && !p.error));
  /** The files the zip will hold besides the project folders: each once (case ignored, as on the card). */
  const files = computed<ShareFile[]>(() => {
    const seen = new Map<string, ShareFile>();
    for (const p of chosen.value) for (const f of p.files) if (!seen.has(f.path.toLowerCase())) seen.set(f.path.toLowerCase(), f);
    return [...seen.values()];
  });
  const factoryFiles = computed(() => files.value.filter((f) => f.factory));
  const missing = computed(() => [...new Set(chosen.value.flatMap((p) => p.missing))]);
  /** Size of what goes in (audio is stored as it is, so about the zip's size). */
  const bytes = computed(
    () =>
      chosen.value.reduce((n, p) => n + p.project_bytes, 0) +
      files.value.filter((f) => includeFactory.value || !f.factory).reduce((n, f) => n + f.bytes, 0),
  );
  const canWrite = computed(() => chosen.value.length > 0 && !writing.value && !loading.value);

  function toggle(name: string) {
    const next = new Set(picked.value);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    picked.value = next;
  }

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onShareProgress((p) => {
      if (writing.value) progress.value = p;
    });
    await api.onShareDone((d) => {
      writing.value = false;
      progress.value = null;
      if (d.kind === "failed") error.value = d.message === "Cancelled." ? null : d.message;
      else result.value = d;
    });
  }

  /** Called each time the tool opens: the projects are read again (one may have been saved on the Tonverk). */
  async function detect() {
    await ensureListeners();
    await cardStore.init();
    await load();
  }

  watch(card, () => {
    plan.value = null;
    picked.value = new Set();
    result.value = null;
    error.value = null;
    void load();
  });

  /** The card changed on disk: the list is read again while the tool is on screen and no zip is being written. */
  watch(
    () => cardStore.indexChanged,
    (ch) => {
      if (ch && ch.root === card.value && screen.value === "share_projects" && !writing.value) void load();
    },
  );

  async function load(fresh = false) {
    const root = card.value;
    if (!root || loading.value) return;
    loading.value = true;
    error.value = null;
    try {
      const p = await api.sharePlan(root, fresh);
      if (root !== card.value) return;
      plan.value = p;
      // Projects gone from the card are no longer picked.
      const names = new Set(p.projects.filter((x) => !x.error).map((x) => x.name));
      picked.value = new Set([...picked.value].filter((n) => names.has(n)));
    } catch (e) {
      error.value = String(e);
    } finally {
      loading.value = false;
    }
  }

  async function write(dest: string) {
    const root = card.value;
    if (!root || !canWrite.value) return;
    await ensureListeners();
    writing.value = true;
    progress.value = null;
    result.value = null;
    error.value = null;
    try {
      await api.startShare(root, { projects: chosen.value.map((p) => p.name), include_factory: includeFactory.value }, dest);
    } catch (e) {
      writing.value = false;
      error.value = String(e);
    }
  }

  const cancel = () => api.cancelShare();

  return { card, plan, loading, writing, progress, percent, result, error, picked, includeFactory, chosen, files, factoryFiles, missing, bytes, canWrite, toggle, detect, load, write, cancel };
});
