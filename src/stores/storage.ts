import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../api";
import type { FileCategory, StorageNode, StorageProgress, StorageReport } from "../types";
import { useCardStore } from "./card";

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
  const card = useCardStore();
  const root = ref<string | null>(null);
  /** The report follows the app's card until another folder is chosen by hand. */
  const followsCard = ref(true);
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

  /** On opening the view: scans the card when following it and nothing is shown for it yet. */
  async function detect() {
    await card.init();
    if (followsCard.value && card.root && (root.value !== card.root || (!report.value && !scanning.value))) await setRoot(card.root);
  }

  // Another card drops the report; the view scans the new one when it is opened (see detect).
  watch(
    () => card.root,
    (r) => {
      if (!followsCard.value || r === root.value) return;
      root.value = r;
      report.value = null;
      path.value = [];
      hovered.value = null;
    },
  );

  /** Selects a folder (the card, or any folder on disk) and scans it right away. */
  async function setRoot(dir: string) {
    followsCard.value = dir === card.root;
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

  return { root, followsCard, report, scanning, progress, percent, error, path, hovered, current, detect, setRoot, scan, zoomInto, zoomTo };
});
