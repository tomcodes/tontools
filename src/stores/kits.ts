import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../api";
import type { KitRole, PadState, PoolFile, SavedKit } from "../types";
import { useCardStore } from "./card";
import { screen } from "../nav";
import { DRUM_KEYS, LIVE_VELOCITY } from "./samples";

/** Pitches of the 8 pads of a drum set (kit.rs `PAD_PITCHES`): the white keys C4…C5. */
export const PAD_PITCHES = [60, 62, 64, 65, 67, 69, 71, 72];
export const PAD_COUNT = PAD_PITCHES.length;

export const ROLES: { id: KitRole; label: string }[] = [
  { id: "kick", label: "Kick" },
  { id: "snare", label: "Snare" },
  { id: "clap", label: "Clap" },
  { id: "rim", label: "Rim" },
  { id: "closed_hat", label: "Closed hat" },
  { id: "open_hat", label: "Open hat" },
  { id: "tom", label: "Tom" },
  { id: "cymbal", label: "Cymbal" },
  { id: "perc", label: "Perc" },
];
export const roleLabel = (r: KitRole | null) => (r ? ROLES.find((x) => x.id === r)?.label ?? r : "Any");

const DEFAULT_ROLES: KitRole[] = ["kick", "snare", "clap", "closed_hat", "open_hat", "tom", "perc", "cymbal"];
export const KIT_COUNTS = [1, 2, 4, 6, 8, 12];
/** Results shown at most in the replace list. */
export const SWAP_LIMIT = 500;

export type KitMode = "drums" | "chaos";

export interface Pad {
  rel: string | null;
  /** What the pad draws in Drums mode; null in Chaos mode. */
  role: KitRole | null;
  /** Kept by a new roll. */
  locked: boolean;
}
export interface Kit {
  id: number;
  pads: Pad[];
}

/** The pad being replaced, the sample it had, and the replace list's state. */
interface Swap {
  pad: number;
  before: string | null;
  cursor: string | null;
  query: string;
  /** Every one-shot instead of only the pad's role. */
  all: boolean;
}

const SETTINGS_KEY = "tontools.kitGenerator";
interface Settings {
  mode: KitMode;
  count: number;
  user: boolean;
  factory: boolean;
  roles: KitRole[];
}
function loadSettings(): Settings {
  const d: Settings = { mode: "drums", count: 6, user: true, factory: true, roles: [...DEFAULT_ROLES] };
  try {
    const v = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}");
    return { ...d, ...v, roles: Array.isArray(v.roles) && v.roles.length === PAD_COUNT ? v.roles : d.roles };
  } catch {
    return d;
  }
}

export const fileName = (rel: string) => rel.split("/").pop()!.replace(/\.[^.]+$/, "");
export const folderName = (rel: string) => rel.split("/").slice(-2, -1)[0] ?? "";

/** Kit Generator: kits drawn at random from the card's one-shots, played live, saved as `.eldrum`. */
export const useKitsStore = defineStore("kits", () => {
  const card = useCardStore();
  const saved0 = loadSettings();
  const mode = ref<KitMode>(saved0.mode);
  const count = ref(saved0.count);
  const user = ref(saved0.user);
  const factory = ref(saved0.factory);
  /** Role of each pad for the next rolls (Drums mode). */
  const roles = ref<KitRole[]>(saved0.roles);
  watch([mode, count, user, factory, roles], () =>
    localStorage.setItem(SETTINGS_KEY, JSON.stringify({ mode: mode.value, count: count.value, user: user.value, factory: factory.value, roles: roles.value })),
    { deep: true },
  );

  const pool = shallowRef<PoolFile[]>([]);
  /** Card and folders the pool was read for. */
  const poolKey = ref<string | null>(null);
  const loadingPool = ref(false);
  const poolError = ref<string | null>(null);
  const byRole = computed(() => {
    const m = new Map<KitRole | null, PoolFile[]>();
    for (const f of pool.value) {
      const list = m.get(f.role) ?? [];
      list.push(f);
      m.set(f.role, list);
    }
    return m;
  });
  const roleOf = computed(() => new Map(pool.value.map((f) => [f.rel, f.role])));

  const kits = ref<Kit[]>([]);
  const active = ref(0);
  const padStates = ref<PadState[]>([]);
  const arming = ref(false);
  const armError = ref<string | null>(null);
  const swap = ref<Swap | null>(null);
  const saving = ref(false);
  const saved = ref<SavedKit | null>(null);
  const saveError = ref<string | null>(null);
  let nextId = 1;

  const kit = computed(() => kits.value[active.value] ?? null);

  /** The card changed on disk: the pool is made again (the kits on screen keep their pads), now while the tool
   * is on screen, else on its next opening. */
  watch(
    () => card.indexChanged,
    (ch) => {
      if (!ch || ch.root !== card.root || !poolKey.value) return;
      poolKey.value = null;
      if (screen.value === "kit_generator") void loadPool(true);
    },
  );

  /** `quiet`: the pool shown stays until the new one arrives (no loading state). */
  async function loadPool(quiet = false) {
    const root = card.root;
    if (!root) return;
    const key = `${root}|${user.value}|${factory.value}`;
    if (poolKey.value === key && pool.value.length) return;
    if (!quiet) loadingPool.value = true;
    poolError.value = null;
    try {
      pool.value = await api.kitPool(root, user.value, factory.value);
      poolKey.value = key;
    } catch (e) {
      pool.value = [];
      poolError.value = String(e);
    } finally {
      if (!quiet) loadingPool.value = false;
    }
  }

  /** The files a pad of `role` can draw: those of the role, or every one-shot for Any. */
  function candidates(role: KitRole | null): PoolFile[] {
    return role ? byRole.value.get(role) ?? [] : pool.value;
  }

  function draw(role: KitRole | null, taken: Set<string>): string | null {
    const list = candidates(role);
    if (!list.length) return null;
    for (let i = 0; i < 20; i++) {
      const f = list[Math.floor(Math.random() * list.length)];
      if (!taken.has(f.rel)) return f.rel;
    }
    return list[Math.floor(Math.random() * list.length)].rel;
  }

  const padRole = (p: number): KitRole | null => (mode.value === "drums" ? roles.value[p] : null);

  function drawKit(k: Kit) {
    const taken = new Set(k.pads.filter((p) => p.locked && p.rel).map((p) => p.rel!));
    k.pads.forEach((pad, p) => {
      if (pad.locked) return;
      pad.role = padRole(p);
      pad.rel = draw(pad.role, taken);
      if (pad.rel) taken.add(pad.rel);
    });
  }

  function newKit(): Kit {
    const k: Kit = { id: nextId++, pads: Array.from({ length: PAD_COUNT }, (_, p) => ({ rel: null, role: padRole(p), locked: false })) };
    drawKit(k);
    return k;
  }

  /** New kits for every pad not locked, as many as asked. */
  async function rollAll() {
    await loadPool();
    if (!pool.value.length) return;
    cancelSwap();
    const next = kits.value.slice(0, count.value);
    next.forEach(drawKit);
    while (next.length < count.value) next.push(newKit());
    kits.value = next;
    if (active.value >= next.length) active.value = 0;
    saved.value = null;
    await arm();
    void api.preloadKits(card.root!, [...new Set(next.flatMap((k) => k.pads.map((p) => p.rel).filter((r): r is string => !!r)))]).catch(() => {});
  }

  async function rollKit(i: number) {
    const k = kits.value[i];
    if (!k) return;
    drawKit(k);
    if (i === active.value) await arm();
    else await select(i);
  }

  async function rollPad(p: number) {
    const k = kit.value;
    if (!k) return;
    const taken = new Set(k.pads.filter((x, i) => i !== p && x.rel).map((x) => x.rel!));
    k.pads[p].rel = draw(k.pads[p].role, taken);
    await arm();
  }

  function toggleLock(p: number) {
    const pad = kit.value?.pads[p];
    if (pad) pad.locked = !pad.locked;
  }

  /** Another role for a pad: kept for the next rolls, and the pad drawn again. */
  async function setRole(p: number, role: KitRole) {
    roles.value[p] = role;
    const pad = kit.value?.pads[p];
    if (!pad) return;
    pad.role = role;
    await rollPad(p);
  }

  async function select(i: number) {
    if (i < 0 || i >= kits.value.length) return;
    if (i !== active.value) cancelSwap();
    active.value = i;
    saved.value = null;
    saveError.value = null;
    await arm();
  }

  /** Puts the active kit on the live output (swapped in place of the one playing). */
  async function arm() {
    const root = card.root;
    const k = kit.value;
    if (!root || !k) return;
    arming.value = true;
    try {
      const states = await api.armKit(root, k.pads.map((p) => p.rel));
      if (kit.value === k) {
        padStates.value = states;
        armError.value = null;
      }
    } catch (e) {
      if (!String(e).includes("superseded")) armError.value = String(e);
    } finally {
      arming.value = false;
    }
  }

  // ------------------------------------------------------------ replacing a pad (hot-swap)

  function startSwap(p: number) {
    const pad = kit.value?.pads[p];
    if (!pad) return;
    if (swap.value?.pad === p) return cancelSwap();
    cancelSwap();
    swap.value = { pad: p, before: pad.rel, cursor: pad.rel, query: "", all: !pad.role };
  }

  /** The list the pad being replaced picks from: its role (or everything), matching every word typed. */
  const swapList = computed<PoolFile[]>(() => {
    const s = swap.value;
    const pad = s && kit.value?.pads[s.pad];
    if (!s || !pad) return [];
    const words = s.query.toLowerCase().split(/\s+/).filter(Boolean);
    const base = s.all || !pad.role ? pool.value : candidates(pad.role);
    const out: PoolFile[] = [];
    for (const f of base) {
      const l = f.rel.toLowerCase();
      if (words.every((w) => l.includes(w))) {
        out.push(f);
        if (out.length >= SWAP_LIMIT) break;
      }
    }
    return out;
  });

  /** Highlighting a file puts it on the pad at once, as Ableton Live's hot-swap does. */
  async function swapTo(rel: string) {
    const s = swap.value;
    const pad = s && kit.value?.pads[s.pad];
    if (!s || !pad) return;
    s.cursor = rel;
    pad.rel = rel;
    await arm();
  }

  function swapMove(delta: number) {
    const list = swapList.value;
    if (!list.length || !swap.value) return;
    const i = list.findIndex((f) => f.rel === swap.value!.cursor);
    const next = list[Math.min(list.length - 1, Math.max(0, i < 0 ? 0 : i + delta))];
    if (next && next.rel !== swap.value.cursor) void swapTo(next.rel);
  }

  /** Keeps the sample on the pad and closes the list. */
  function keepSwap() {
    swap.value = null;
  }

  /** Puts back the sample the pad had. */
  function cancelSwap() {
    const s = swap.value;
    if (!s) return;
    swap.value = null;
    const pad = kit.value?.pads[s.pad];
    if (pad && pad.rel !== s.before) {
      pad.rel = s.before;
      void arm();
    }
  }

  // ------------------------------------------------------------ playing

  const held = ref(new Map<string, number>());

  /** A key went down: true when it is one of the pad keys. */
  function keyDown(code: string): boolean {
    const p = DRUM_KEYS.indexOf(code);
    if (p < 0 || !kit.value) return false;
    if (held.value.has(code)) return true;
    held.value.set(code, PAD_PITCHES[p]);
    api.liveNote(PAD_PITCHES[p], LIVE_VELOCITY).catch(() => {});
    return true;
  }
  function keyUp(code: string) {
    const note = held.value.get(code);
    if (note === undefined) return;
    held.value.delete(code);
    api.liveNote(note, 0).catch(() => {});
  }
  function allOff() {
    held.value.clear();
    api.liveAllOff().catch(() => {});
  }
  const padDown = (p: number) => [...held.value.values()].includes(PAD_PITCHES[p]);

  function leave() {
    cancelSwap();
    held.value.clear();
    api.disarmLive().catch(() => {});
  }

  // ------------------------------------------------------------ saving

  async function save(name: string) {
    const root = card.root;
    const k = kit.value;
    if (!root || !k) return;
    saving.value = true;
    saveError.value = null;
    saved.value = null;
    try {
      saved.value = await api.saveKit(root, name, k.pads.map((p) => p.rel));
    } catch (e) {
      saveError.value = String(e);
    } finally {
      saving.value = false;
    }
  }

  // Another card, or other folders: the pool is read again on the next roll.
  watch(
    () => [card.root, user.value, factory.value],
    () => {
      pool.value = [];
      poolKey.value = null;
    },
  );

  return {
    mode, count, user, factory, roles, pool, loadingPool, poolError, byRole, roleOf, kits, active, kit, padStates, arming, armError,
    swap, swapList, saving, saved, saveError,
    loadPool, candidates, rollAll, rollKit, rollPad, toggleLock, setRole, select, arm, startSwap, swapTo, swapMove, keepSwap, cancelSwap,
    keyDown, keyUp, allOff, padDown, leave, save,
  };
});
