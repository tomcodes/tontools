import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import type { BackupProgress, BackupScan, BackupSummary, SdCard } from "../types";

export const useBackupStore = defineStore("backup", () => {
  const cards = ref<SdCard[]>([]);
  const source = ref<string | null>(null);
  const dest = ref<string | null>(null);
  let settingsLoaded = false;
  const scan = ref<BackupScan | null>(null);
  const scanning = ref(false);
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
    await api.onBackupProgress((p) => {
      progress.value = p;
      updateEta(p);
    });
    await api.onBackupDone((d) => {
      running.value = false;
      if (d.kind === "finished") {
        summary.value = d;
        rescan();
      } else {
        error.value = d.message;
      }
    });
  }

  function persist() {
    api.saveBackupSettings({ source: source.value, dest: dest.value }).catch(() => {});
  }

  /** Restores the last used locations; the source is only kept if the card is still there. */
  async function restoreSettings() {
    if (settingsLoaded) return;
    settingsLoaded = true;
    try {
      const s = await api.loadBackupSettings();
      dest.value = s.dest;
      if (s.source) {
        try {
          await api.validateUserDir(s.source);
          source.value = s.source;
        } catch {
          /* card not mounted or moved: fall back to detection */
        }
      }
    } catch {
      /* no settings yet */
    }
  }

  async function detect() {
    await ensureListeners();
    await restoreSettings();
    try {
      cards.value = await api.detectSdCards();
      if (!source.value && cards.value.length === 1) {
        source.value = cards.value[0].user_dir;
        persist();
      }
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
    await rescan();
  }

  /** Accepts only the `User` folder of a Tonverk SD card (checked in Rust, also enforced on scan and run). */
  async function setSource(path: string) {
    try {
      await api.validateUserDir(path);
    } catch (e) {
      error.value = String(e);
      return;
    }
    source.value = path;
    summary.value = null;
    error.value = null;
    persist();
    await rescan();
  }

  function setDest(path: string) {
    dest.value = path;
    summary.value = null;
    persist();
    rescan();
  }

  async function rescan() {
    if (!source.value || !dest.value) {
      scan.value = null;
      return;
    }
    scanning.value = true;
    try {
      scan.value = await api.scanBackup(source.value, dest.value);
      deleteExtras.value = false; // every new inventory needs a fresh confirmation
      error.value = null;
    } catch (e) {
      scan.value = null;
      error.value = String(e);
    } finally {
      scanning.value = false;
    }
  }

  async function start() {
    if (!source.value || !dest.value) return;
    running.value = true;
    startedAt = Date.now();
    etaSecs.value = null;
    progress.value = null;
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

  return { cards, source, dest, scan, scanning, running, progress, summary, error, deleteExtras, ready, hasWork, percent, etaSecs, detect, setSource, setDest, rescan, start, cancel };
});
