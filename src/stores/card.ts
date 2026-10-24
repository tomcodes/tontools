import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import type { SdCard } from "../types";

/** A path under the card, written with the root's own separator (`E:\` on Windows, `/Volumes/…` on macOS). */
export function cardPath(root: string, ...parts: string[]): string {
  const sep = root.includes("\\") ? "\\" : "/";
  return [root.replace(/[\\/]+$/, ""), ...parts].join(sep);
}

/**
 * The Tonverk SD card every card tool works on: picked once for the whole app (top bar) and
 * remembered across launches. Always the card root; a copy of the card on disk works too.
 */
export const useCardStore = defineStore("card", () => {
  const cards = ref<SdCard[]>([]);
  const root = ref<string | null>(null);
  const error = ref<string | null>(null);
  /** The card is mounted read-only (lock switch, or a disk mounted read-only): tools that write warn up front. */
  const readOnly = ref(false);
  let started: Promise<void> | null = null;

  const label = computed(() => {
    if (!root.value) return null;
    return cards.value.find((c) => c.root === root.value)?.label ?? root.value.split(/[\\/]/).filter(Boolean).pop() ?? root.value;
  });

  /** Restores the saved card, else takes the only card plugged in. Runs once; tools await it. */
  function init(): Promise<void> {
    started ??= (async () => {
      root.value = await api.loadCard().catch(() => null);
      await detect(true);
      await refreshReadOnly();
    })();
    return started;
  }

  /** Lists the mounted cards; with `pickSingle`, and no card chosen, takes the only one. */
  async function detect(pickSingle = false) {
    try {
      cards.value = await api.detectSdCards();
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
    if (pickSingle && !root.value && cards.value.length === 1) await set(cards.value[0].root);
    else await refreshReadOnly();
  }

  async function refreshReadOnly() {
    readOnly.value = root.value ? await api.isReadOnly(root.value).catch(() => false) : false;
  }

  /** A card root or its User folder (resolved to the root); anything else is refused. */
  async function set(path: string) {
    try {
      root.value = await api.validateCard(path);
      error.value = null;
    } catch (e) {
      error.value = String(e);
      return;
    }
    api.saveCard(root.value).catch(() => {});
    await refreshReadOnly();
  }

  function clear() {
    root.value = null;
    readOnly.value = false;
    api.saveCard(null).catch(() => {});
  }

  return { cards, root, error, readOnly, label, init, detect, refreshReadOnly, set, clear };
});
