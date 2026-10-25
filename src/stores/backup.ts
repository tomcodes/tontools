import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../api";
import type { BackupProgress, BackupScan, BackupSummary, ScanProgress } from "../types";
import { useCardStore } from "./card";

export const useBackupStore = defineStore("backup", () => {
  const card = useCardStore();
  /** The app's card (top bar): the whole card is backed up. */
  const source = computed(() => card.root);
  const dest = ref<string | null>(null);
  let settingsLoaded = false;
  // Tens of thousands of entries on a first backup, never mutated: no deep reactivity.
  const scan = shallowRef<BackupScan | null>(null);
  const scanning = ref(false);
  /** Where the scan stands, also during the one at the start of a run; null when none is going on. */
  const scanProgress = ref<ScanProgress | null>(null);
  /** 0..100 while the total is known; null before. */
  const scanPercent = computed<number | null>(() => {
    const p = scanProgress.value;
    return p && p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : null;
  });
  const running = ref(false);
  const progress = ref<BackupProgress | null>(null);
  const summary = ref<BackupSummary | null>(null);
  const error = ref<string | null>(null);
  /** Per-run confirmation: also delete from the backup the files that are gone from the card. */
  const deleteExtras = ref(false);
  let listening = false;

  const ready = computed(() => !!source.value && !!dest.value && !running.value && !scanning.value);
  const hasWork = computed(() => {
    const s = scan.value;
    return !!s && (s.to_copy.length > 0 || (deleteExtras.value && s.extra.length > 0));
  });
  const percent = computed(() => {
    const p = progress.value;
    if (!p || p.total_bytes === 0) return 0;
    return Math.min(100, Math.round((p.done_bytes / p.total_bytes) * 100));
  });
  /** Wall-clock start of the current run, for the estimate. */
  let startedAt = 0;
  /** Seconds left at the current average rate; null until enough has been copied to tell. */
  const etaSecs = ref<number | null>(null);
  function updateEta(p: BackupProgress) {
    const elapsed = (Date.now() - startedAt) / 1000;
    if (elapsed < 1 || p.done_bytes === 0) {
      etaSecs.value = null;
      return;
    }
    const rate = p.done_bytes / elapsed;
    etaSecs.value = Math.max(0, (p.total_bytes - p.done_bytes) / rate);
  }

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onBackupScanProgress((p) => {
      if (scanning.value || (running.value && !progress.value)) scanProgress.value = p;
    });
    await api.onBackupProgress((p) => {
      scanProgress.value = null;
      progress.value = p;
      updateEta(p);
    });
    await api.onBackupDone((d) => {
      running.value = false;
      scanProgress.value = null;
      if (d.kind === "finished") {
        summary.value = d;
        rescan();
      } else {
        error.value = d.message;
      }
    });
  }

  function persist() {
    api.saveBackupSettings({ dest: dest.value }).catch(() => {});
  }

  /** Restores the last backup folder. */
  async function restoreSettings() {
    if (settingsLoaded) return;
    settingsLoaded = true;
    try {
      dest.value = (await api.loadBackupSettings()).dest;
    } catch {
      /* no settings yet */
    }
  }

  async function detect() {
    await ensureListeners();
    await restoreSettings();
    await card.init();
    await rescan();
  }

  watch(source, () => {
    summary.value = null;
    error.value = null;
    if (settingsLoaded) void rescan();
  });

  function setDest(path: string) {
    dest.value = path;
    summary.value = null;
    scan.value = null; // the counts of the previous folder would read as this one's
    persist();
    rescan();
  }

  async function rescan() {
    if (!source.value || !dest.value) {
      scan.value = null;
      return;
    }
    scanning.value = true;
    scanProgress.value = null;
    const [src, dst] = [source.value, dest.value];
    try {
      const result = await api.scanBackup(src, dst);
      if (source.value !== src || dest.value !== dst) return; // changed meanwhile: that scan is running
      // Building the folder tree of a first backup takes a moment: the phase is painted before it starts.
      scanProgress.value = { phase: "Preparing the list", done: 0, total: 0 };
      await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
      scan.value = result;
      deleteExtras.value = false; // every new inventory needs a fresh confirmation
      error.value = null;
    } catch (e) {
      scan.value = null;
      error.value = String(e);
    } finally {
      if (source.value === src && dest.value === dst) {
        scanning.value = false;
        scanProgress.value = null;
      }
    }
  }

  async function start() {
    if (!source.value || !dest.value) return;
    running.value = true;
    startedAt = Date.now();
    etaSecs.value = null;
    progress.value = null;
    scanProgress.value = null;
    summary.value = null;
    error.value = null;
    try {
      await api.startBackup(source.value, dest.value, deleteExtras.value);
    } catch (e) {
      running.value = false;
      error.value = String(e);
    }
  }

  function cancel() {
    api.cancelBackup();
  }

  return { source, dest, scan, scanning, scanProgress, scanPercent, running, progress, summary, error, deleteExtras, ready, hasWork, percent, etaSecs, detect, setDest, rescan, start, cancel };
});
