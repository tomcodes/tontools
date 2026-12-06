import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { IndexProgress, SdCard } from "../types";

/** A path under the card, written with the root's own separator (`E:\` on Windows, `/Volumes/…` on macOS). */
export function cardPath(root: string, ...parts: string[]): string {
  const sep = root.includes("\\") ? "\\" : "/";
  return [root.replace(/[\\/]+$/, ""), ...parts].join(sep);
}

/** Whether `path` is `root` or sits inside it (either separator). */
export function isUnder(path: string, root: string): boolean {
  const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");
  const p = norm(path);
  const r = norm(root);
  return p === r || p.startsWith(r + "/");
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
  /** The folder being walked for the shared file index (by any tool), null when none. */
  const walk = ref<IndexProgress | null>(null);
  void api.onIndexProgress((p) => {
    walk.value = p.finished ? null : p;
  });
  /** The last folder whose index changed by itself, with a counter so the same folder twice is seen. */
  const indexChanged = ref<{ root: string; n: number } | null>(null);
  void api.onIndexChanged((r) => {
    indexChanged.value = { root: r, n: (indexChanged.value?.n ?? 0) + 1 };
  });
  // The card is walked as soon as it is known (restored at launch, picked, the only one plugged in),
  // in the background: the tools find its index ready.
  watch(root, (r) => {
    if (r) api.indexCard(r).catch(() => {});
  });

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

  return { cards, root, error, readOnly, label, walk, indexChanged, init, detect, refreshReadOnly, set, clear };
});
