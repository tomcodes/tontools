import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { ElmultiEntry } from "../types";
import { cardPath, isUnder, useCardStore } from "./card";

const FOLDER_KEY = "tontools.editFolder";

/** The multi-samples Edit offers to open: every `.elmulti` under the card's `User/` folder by default, or under a
 *  folder chosen by hand (kept across launches). */
export const useEditLibraryStore = defineStore("editLibrary", () => {
  const card = useCardStore();
  const cardFolder = computed(() => (card.root ? cardPath(card.root, "User") : null));
  /** A folder chosen by hand; null = the card. */
  const chosen = ref<string | null>(localStorage.getItem(FOLDER_KEY));
  const followsCard = computed(() => chosen.value === null);
  const folder = computed(() => chosen.value ?? cardFolder.value);
  const multis = ref<ElmultiEntry[]>([]);
  /** The folder `multis` lists (null: nothing listed yet). */
  const listedFor = ref<string | null>(null);
  const listing = ref(false);
  const error = ref<string | null>(null);
  const filter = ref("");

  async function list() {
    const dir = folder.value;
    if (!dir) {
      multis.value = [];
      listedFor.value = null;
      return;
    }
    listing.value = listedFor.value !== dir;
    error.value = null;
    try {
      const found = await api.listElmultis(dir);
      if (folder.value !== dir) return;
      multis.value = found;
      listedFor.value = dir;
    } catch (e) {
      if (folder.value !== dir) return;
      multis.value = [];
      listedFor.value = dir;
      error.value = String(e);
    } finally {
      if (folder.value === dir) listing.value = false;
    }
  }

  function setFolder(dir: string | null) {
    chosen.value = dir && dir !== cardFolder.value ? dir : null;
    if (chosen.value) localStorage.setItem(FOLDER_KEY, chosen.value);
    else localStorage.removeItem(FOLDER_KEY);
  }

  async function init() {
    await card.init();
    if (listedFor.value !== folder.value) await list();
  }

  watch(folder, () => void list());
  /** A file added, saved or removed under the folder: listed again in place. */
  watch(
    () => card.indexChanged,
    (ch) => {
      if (ch && folder.value && (isUnder(folder.value, ch.root) || isUnder(ch.root, folder.value))) void list();
    },
  );

  const visible = computed(() => {
    const words = filter.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return multis.value;
    return multis.value.filter((m) => {
      const hay = `${m.name} ${relDir(m.path)}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
  });

  /** The folders between the root listed and the multi-sample's own folder ("" when it sits right under the root or
   *  in `Multi-sampled Instruments`; its own folder left out when it bears the multi-sample's name, as Slice writes them). */
  function relDir(path: string): string {
    const root = (folder.value ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
    const p = path.replace(/\\/g, "/");
    const rel = root && p.startsWith(root + "/") ? p.slice(root.length + 1) : p;
    const parts = rel.split("/");
    parts.pop();
    const name = (path.split(/[\\/]/).pop() ?? "").replace(/\.elmulti$/i, "");
    if (parts.length && parts[parts.length - 1].toLowerCase() === name.toLowerCase()) parts.pop();
    // The card's own folder for multi-samples goes without saying.
    if (parts[0]?.toLowerCase() === "multi-sampled instruments") parts.shift();
    return parts.join(" / ");
  }

  return { cardFolder, folder, followsCard, multis, listedFor, listing, error, filter, visible, relDir, list, setFolder, init };
});
