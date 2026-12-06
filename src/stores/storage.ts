import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../api";
import type { FileCategory, StorageNode, StorageProgress, StorageReport } from "../types";
import { isUnder, useCardStore } from "./card";
import { screen } from "../nav";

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
  /** The scan in flight was started by a change of the folder on disk: the report shown stays, zoom kept. */
  const refreshing = ref(false);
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
        refreshing.value = false;
        void scan();
        return;
      }
      if (d.kind === "finished") {
        // After a change on disk, the zoom follows the same folders in the new tree, as far as they still exist.
        const kept: StorageNode[] = [];
        if (refreshing.value) {
          let node: StorageNode = d.tree;
          for (const old of path.value) {
            const next = node.children.find((c) => c.is_dir && c.rel === old.rel);
            if (!next) break;
            kept.push(next);
            node = next;
          }
        }
        refreshing.value = false;
        report.value = d;
        path.value = kept;
        hovered.value = null;
      } else {
        refreshing.value = false;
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

  /** The folder changed on disk (another program, a write of Tontools, the card put back): the report is
   * made again from the index while on screen, report and zoom kept until it arrives; else on the next opening. */
  watch(
    () => card.indexChanged,
    (ch) => {
      if (!ch || !root.value || !isUnder(root.value, ch.root) || scanning.value) return;
      if (screen.value === "sd_report") void scan(false, true);
      else {
        report.value = null;
        path.value = [];
      }
    },
  );

  /** `fresh`: walk the folder again (the Scan button) instead of reading the index kept since the last walk.
   * `quiet`: the report shown stays while the new one is made (no progress shown). */
  async function scan(fresh = false, quiet = false) {
    if (!root.value || scanning.value) return;
    refreshing.value = quiet;
    await ensureListeners();
    scanRoot = root.value;
    scanning.value = true;
    progress.value = null;
    error.value = null;
    try {
      await api.startStorageScan(root.value, fresh);
    } catch (e) {
      scanning.value = false;
      refreshing.value = false;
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

  return { root, followsCard, report, scanning, refreshing, progress, percent, error, path, hovered, current, detect, setRoot, scan, zoomInto, zoomTo };
});
