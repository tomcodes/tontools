import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { ProjectInfo, ProjectProgress } from "../types";
import { useCardStore } from "./card";

export const useProjectStore = defineStore("project", () => {
  const cardStore = useCardStore();
  /** Root of the card whose projects are listed: the app's card (top bar). */
  const card = computed(() => cardStore.root);
  const projects = ref<string[]>([]);
  /** Name of the project loaded on the Tonverk, from the card's system database. */
  const activeName = ref<string | null>(null);
  const selected = ref<string | null>(null);
  const info = ref<ProjectInfo | null>(null);
  const loading = ref(false);
  const error = ref<string | null>(null);
  /** Which multi-sample is expanded in the mappings list. */
  const openMapping = ref<number | null>(null);
  /** The open project sits on a read-only volume: rename and duplicate are refused. */
  const readOnly = ref(false);
  /** Reading the device's working copy to find the active project (big: the screen does not wait for it). */
  const readingActive = ref(false);
  /** Card whose active project was read; read again only for another card. */
  let activeFor: string | null = null;
  const progress = ref<ProjectProgress | null>(null);
  let listening = false;
  const percent = computed(() => {
    const p = progress.value;
    return p && p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : 0;
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onProjectProgress((p) => (progress.value = p));
  }

  const missing = computed(() =>
    info.value ? [...info.value.samples, ...info.value.wavetables].filter((s) => s.exists === false) : [],
  );
  const unusedByMappings = computed(() => info.value?.samples.filter((s) => s.slot_uses === 0) ?? []);

  async function detect() {
    await ensureListeners();
    await cardStore.init();
    await refreshList();
  }

  watch(card, () => {
    selected.value = null;
    info.value = null;
    activeName.value = null;
    error.value = null;
    void refreshList();
  });

  /** The card changed on disk: the list is read again, and the open project too (its samples may be back),
   * without clearing what is shown; the device's working copy is read again as well. */
  watch(
    () => cardStore.indexChanged,
    (ch) => {
      if (!ch || ch.root !== card.value) return;
      activeFor = null;
      void refreshList();
      if (selected.value && !loading.value) void reread(selected.value);
    },
  );

  async function reread(dir: string) {
    try {
      const next = await api.inspectProject(dir);
      if (selected.value === dir) info.value = next;
    } catch (e) {
      if (selected.value === dir) error.value = String(e);
    }
  }

  async function refreshList() {
    if (!card.value) {
      projects.value = [];
      activeName.value = null;
      return;
    }
    try {
      projects.value = await api.listProjects(card.value);
    } catch (e) {
      projects.value = [];
      error.value = String(e);
    }
    if (activeFor !== card.value) void readActive(card.value);
  }

  async function readActive(root: string) {
    activeFor = root;
    readingActive.value = true;
    try {
      const name = await api.activeProject(root);
      if (card.value === root) activeName.value = name;
    } catch {
      if (card.value === root) activeName.value = null;
    } finally {
      readingActive.value = false;
      if (!loading.value) progress.value = null;
    }
  }

  const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const isActive = (dir: string) => !!activeName.value && baseName(dir).toLowerCase() === activeName.value.toLowerCase();
  const selectedIsActive = computed(() => !!selected.value && isActive(selected.value));

  async function open(dir: string) {
    selected.value = dir;
    info.value = null;
    error.value = null;
    openMapping.value = null;
    loading.value = true;
    progress.value = null;
    try {
      info.value = await api.inspectProject(dir);
      readOnly.value = await api.isReadOnly(dir).catch(() => false);
    } catch (e) {
      error.value = String(e);
    } finally {
      loading.value = false;
      if (!readingActive.value) progress.value = null;
    }
  }

  /** Copies the open project under `newName`, refreshes the list and opens the copy. */
  async function duplicate(newName: string) {
    if (!selected.value) return;
    error.value = null;
    try {
      const copy = await api.duplicateProject(selected.value, newName);
      await refreshList();
      await open(copy);
    } catch (e) {
      error.value = String(e);
    }
  }

  /** Renames the open project (refused by the backend for the active one) and reopens it. */
  async function rename(newName: string) {
    if (!selected.value) return;
    error.value = null;
    try {
      const moved = await api.renameProject(selected.value, newName);
      await refreshList();
      await open(moved);
    } catch (e) {
      error.value = String(e);
    }
  }

  return { card, projects, activeName, readingActive, progress, percent, selected, info, loading, error, openMapping, readOnly, missing, unusedByMappings, isActive, selectedIsActive, detect, open, duplicate, rename };
});
