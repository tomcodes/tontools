import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import type { FileCategory, SdCard, StorageNode, StorageReport } from "../types";

export const CATEGORY_LABEL: Record<FileCategory, string> = {
  sample: "Samples",
  multi_sample: "Multi-samples (.elmulti)",
  project: "Projects",
  midi: "MIDI",
  other: "Other",
};

export const CATEGORY_COLOR: Record<FileCategory, string> = {
  sample: "#5b9bd5",
  multi_sample: "#7cc4a0",
  project: "#e0b462",
  midi: "#b58ad6",
  other: "#8a8d94",
};

export const useStorageStore = defineStore("storage", () => {
  const cards = ref<SdCard[]>([]);
  const root = ref<string | null>(null);
  const report = ref<StorageReport | null>(null);
  const scanning = ref(false);
  const error = ref<string | null>(null);
  /** Folders zoomed into, from the root down (the root itself excluded). */
  const path = ref<StorageNode[]>([]);
  const hovered = ref<StorageNode | null>(null);

  const current = computed<StorageNode | null>(() => path.value[path.value.length - 1] ?? report.value?.tree ?? null);

  async function detect() {
    try {
      cards.value = await api.detectSdCards();
      if (!root.value && cards.value.length === 1) root.value = cards.value[0].user_dir;
    } catch (e) {
      error.value = String(e);
    }
  }

  function setRoot(dir: string) {
    root.value = dir;
    report.value = null;
    path.value = [];
    hovered.value = null;
  }

  async function scan() {
    if (!root.value || scanning.value) return;
    scanning.value = true;
    error.value = null;
    try {
      report.value = await api.scanStorage(root.value);
      path.value = [];
      hovered.value = null;
    } catch (e) {
      report.value = null;
      error.value = String(e);
    } finally {
      scanning.value = false;
    }
  }

  function zoomInto(node: StorageNode) {
    if (!node.is_dir) return;
    path.value = [...path.value, node];
    hovered.value = null;
  }

  /** Goes back up to `depth` folders below the root (0 = root). */
  function zoomTo(depth: number) {
    path.value = path.value.slice(0, depth);
    hovered.value = null;
  }

  return { cards, root, report, scanning, error, path, hovered, current, detect, setRoot, scan, zoomInto, zoomTo };
});
