import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { api } from "../api";
import type { FileCategory, SdCard, StorageNode, StorageProgress, StorageReport } from "../types";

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
  const report = shallowRef<StorageReport | null>(null);
  const scanning = ref(false);
  const progress = ref<StorageProgress | null>(null);
  let listening = false;
  /** Folder of the scan in flight: a result for another folder (changed meanwhile) is discarded and the new one scanned. */
  let scanRoot: string | null = null;
  const error = ref<string | null>(null);
  /** Folders zoomed into, from the root down (the root itself excluded). */
  const path = shallowRef<StorageNode[]>([]);
  const hovered = shallowRef<StorageNode | null>(null);

  const current = computed<StorageNode | null>(() => path.value[path.value.length - 1] ?? report.value?.tree ?? null);

  /** 0..100 while measuring; null while the total is still unknown (counting phase). */
  const percent = computed<number | null>(() => {
    const p = progress.value;
    if (!p || p.total === 0) return null;
    return Math.min(100, Math.round((p.done / p.total) * 100));
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onStorageProgress((p) => {
      progress.value = p;
    });
    await api.onStorageDone((d) => {
      scanning.value = false;
      progress.value = null;
      if (scanRoot !== root.value) {
        void scan();
        return;
      }
      if (d.kind === "finished") {
        report.value = d;
        path.value = [];
        hovered.value = null;
      } else {
        report.value = null;
        error.value = d.message;
      }
    });
  }

  async function detect() {
    try {
      cards.value = await api.detectSdCards();
      if (!root.value && cards.value.length === 1) await setRoot(cards.value[0].user_dir);
    } catch (e) {
      error.value = String(e);
    }
  }

  /** Selects a folder and scans it right away. */
  async function setRoot(dir: string) {
    root.value = dir;
    report.value = null;
    path.value = [];
    hovered.value = null;
    await scan();
  }

  async function scan() {
    if (!root.value || scanning.value) return;
    await ensureListeners();
    scanRoot = root.value;
    scanning.value = true;
    progress.value = null;
    error.value = null;
    try {
      await api.startStorageScan(root.value);
    } catch (e) {
      scanning.value = false;
      report.value = null;
      error.value = String(e);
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

  return { cards, root, report, scanning, progress, percent, error, path, hovered, current, detect, setRoot, scan, zoomInto, zoomTo };
});
