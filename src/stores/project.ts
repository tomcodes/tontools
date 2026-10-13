import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import type { ProjectInfo, SdCard } from "../types";

export const useProjectStore = defineStore("project", () => {
  const cards = ref<SdCard[]>([]);
  const userDir = ref<string | null>(null);
  const projects = ref<string[]>([]);
  /** Name of the project loaded on the Tonverk, from the card's system database. */
  const activeName = ref<string | null>(null);
  const selected = ref<string | null>(null);
  const info = ref<ProjectInfo | null>(null);
  const loading = ref(false);
  const error = ref<string | null>(null);
  /** Which multi-sample is expanded in the mappings list. */
  const openMapping = ref<number | null>(null);

  const missing = computed(() => info.value?.samples.filter((s) => s.exists === false) ?? []);
  const unusedByMappings = computed(() => info.value?.samples.filter((s) => s.slot_uses === 0) ?? []);

  async function detect() {
    try {
      cards.value = await api.detectSdCards();
      if (!userDir.value && cards.value.length === 1) await setUserDir(cards.value[0].user_dir);
    } catch (e) {
      error.value = String(e);
    }
  }

  async function setUserDir(dir: string) {
    userDir.value = dir;
    selected.value = null;
    info.value = null;
    error.value = null;
    await refreshList();
  }

  async function refreshList() {
    if (!userDir.value) return;
    try {
      projects.value = await api.listProjects(userDir.value);
      activeName.value = await api.activeProject(userDir.value);
    } catch (e) {
      projects.value = [];
      error.value = String(e);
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
    try {
      info.value = await api.inspectProject(dir);
    } catch (e) {
      error.value = String(e);
    } finally {
      loading.value = false;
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

  return { cards, userDir, projects, activeName, selected, info, loading, error, openMapping, missing, unusedByMappings, isActive, selectedIsActive, detect, setUserDir, open, duplicate, rename };
});
