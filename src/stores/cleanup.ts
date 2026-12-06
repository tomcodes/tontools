import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { JunkFile } from "../types";
import { useCardStore } from "./card";
import { screen } from "../nav";

/** Clean Up: the junk and .asd files of the app's card, and their deletion. */
export const useCleanupStore = defineStore("cleanup", () => {
  const cardStore = useCardStore();
  const card = computed(() => cardStore.root);
  const files = ref<JunkFile[]>([]);
  /** Card the list was made for; null until a scan finished. */
  const scannedFor = ref<string | null>(null);
  const scanning = ref(false);
  const deleting = ref(false);
  const error = ref<string | null>(null);
  /** Outcome of the last deletion, shown under the list. */
  const result = ref<{ text: string; failed: boolean } | null>(null);

  const bytes = computed(() => files.value.reduce((s, f) => s + f.size, 0));
  const junkCount = computed(() => files.value.filter((f) => f.kind === "junk_file").length);
  const asdCount = computed(() => files.value.filter((f) => f.kind === "asd_file").length);

  /** On opening the view: the list comes from the card's index, walked again by Refresh. */
  async function detect() {
    await cardStore.init();
    result.value = null;
    await scan();
  }

  /** The card changed on disk (another program, a write of Tontools, the card put back): listed again when the
   * tool is on screen; it is listed again on opening anyway. */
  watch(
    () => cardStore.indexChanged,
    (ch) => {
      if (ch && ch.root === card.value && screen.value === "clean_up" && !deleting.value) void scan();
    },
  );

  watch(card, () => {
    files.value = [];
    scannedFor.value = null;
    result.value = null;
    error.value = null;
    void scan();
  });

  async function scan(fresh = false) {
    const root = card.value;
    if (!root || scanning.value) return;
    scanning.value = true;
    error.value = null;
    try {
      const found = await api.scanJunk(root, fresh);
      if (card.value === root) {
        files.value = found;
        scannedFor.value = root;
      }
    } catch (e) {
      files.value = [];
      error.value = String(e);
    } finally {
      scanning.value = false;
    }
    void cardStore.refreshReadOnly();
  }

  async function remove() {
    if (!card.value || !files.value.length || deleting.value) return;
    deleting.value = true;
    error.value = null;
    try {
      const [removed, failures] = await api.deleteJunk(card.value, files.value.map((f) => f.rel));
      await scan();
      result.value = {
        text: `${removed} file(s) deleted${failures.length ? `, ${failures.length} could not be: ${failures[0]}` : ""}.`,
        failed: failures.length > 0,
      };
    } catch (e) {
      error.value = String(e);
    } finally {
      deleting.value = false;
    }
  }

  return { card, files, scannedFor, scanning, deleting, error, result, bytes, junkCount, asdCount, detect, scan, remove };
});
