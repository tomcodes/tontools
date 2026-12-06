import { defineStore } from "pinia";
import { computed, reactive, ref, shallowRef, triggerRef, watch } from "vue";
import { api } from "../api";
import type { ArmedPreset, AuditionWave, ListProgress, LoopHint, PresetSetup, SampleFile, SampleMeta, Waveform } from "../types";
import { useCardStore } from "./card";
import { screen } from "../nav";

/** A folder of the tree: its sub-folders and files mixed in name order, and the number of files below it. */
export interface FolderNode {
  name: string;
  rel: string;
  /** Folder rel, or "" for a top-level folder. */
  parent: string;
  entries: Entry[];
  total: number;
  bytes: number;
}

export type Entry = { kind: "folder"; name: string; node: FolderNode } | { kind: "file"; name: string; file: SampleFile };

/** One line of the browser: a folder or a file, at its depth. */
export interface Row {
  key: string;
  kind: "folder" | "file";
  name: string;
  depth: number;
  node?: FolderNode;
  file?: SampleFile;
}

/** Columns of the waveform envelope asked for. */
export const WAVE_POINTS = 800;
/** Search results shown at most. */
const MAX_RESULTS = 500;
/** Name order of a file browser: case-insensitive, numbers by value ("Kick 2" before "Kick 10"). */
const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" }).compare;

/** A Tonverk preset, listed with the samples: highlighting it arms it for the computer keyboard. */
export const isPreset = (rel: string) => rel.toLowerCase().endsWith(".tvpst");

/** Computer keyboard → semitones above the octave's C, by physical key (`KeyboardEvent.code`, named
 *  after the QWERTY layout), as Ableton Live lays it out: the middle letter row plays the white keys
 *  (Q S D F… on AZERTY, A S D F… on QWERTY), the row above the black keys. */
export const KEY_NOTES: Record<string, number> = {
  KeyA: 0, KeyW: 1, KeyS: 2, KeyE: 3, KeyD: 4, KeyF: 5, KeyT: 6, KeyG: 7, KeyY: 8, KeyH: 9, KeyU: 10, KeyJ: 11,
  KeyK: 12, KeyO: 13, KeyL: 14, KeyP: 15, Semicolon: 16,
};
/** A drum kit holds 8 samples at most: one key per pad, in order, on the white keys of the middle
 *  letter row (Q S D F G H J K on AZERTY). No black keys, no octave. */
export const DRUM_KEYS = ["KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK"];
/** Octave down / up, as in Ableton Live: W / X on AZERTY, Z / X on QWERTY. */
export const OCTAVE_DOWN = "KeyZ";
export const OCTAVE_UP = "KeyX";
/** MIDI note of the first key at octave shift 0: C3 (60 = C4). */
const BASE_NOTE = 48;
/** Velocity of the notes played from the keyboard. */
export const LIVE_VELOCITY = 100;

const baseName = (rel: string) => rel.slice(rel.lastIndexOf("/") + 1);
const parentOf = (rel: string) => (rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "");

/** The tree of the files listed. `top`: the entries at the top (on a card, Elektron and User; in a
 * folder chosen by hand, its own files too). */
function buildTree(files: SampleFile[]): { top: Entry[]; folders: Map<string, FolderNode> } {
  const folders = new Map<string, FolderNode>();
  const top: Entry[] = [];
  const folder = (rel: string): FolderNode => {
    let node = folders.get(rel);
    if (node) return node;
    node = { name: baseName(rel), rel, parent: parentOf(rel), entries: [], total: 0, bytes: 0 };
    folders.set(rel, node);
    (node.parent ? folder(node.parent).entries : top).push({ kind: "folder", name: node.name, node });
    return node;
  };
  for (const f of files) {
    const parent = parentOf(f.rel);
    (parent ? folder(parent).entries : top).push({ kind: "file", name: baseName(f.rel), file: f });
  }
  const finish = (n: FolderNode): void => {
    n.entries.sort((a, b) => byName(a.name, b.name));
    for (const e of n.entries) {
      if (e.kind === "folder") {
        finish(e.node);
        n.total += e.node.total;
        n.bytes += e.node.bytes;
      } else {
        n.total += 1;
        n.bytes += e.file.size;
      }
    }
  };
  for (const e of top) if (e.kind === "folder") finish(e.node);
  top.sort((a, b) => byName(a.name, b.name));
  return { top, folders };
}

const entryKey = (e: Entry) => (e.kind === "folder" ? e.node.rel : e.file.rel);

/** Samples: browse and audition every audio file of the app's card, or of any folder chosen instead,
 * the way Ableton Live's browser does. */
export const useSamplesStore = defineStore("samples", () => {
  const cardStore = useCardStore();
  const card = computed(() => cardStore.root);
  /** The folder browsed: the card while `followsCard`, else a folder chosen by hand. */
  const followsCard = ref(true);
  const chosen = ref<string | null>(null);
  const root = computed(() => (followsCard.value ? card.value : chosen.value));
  /** Used / unused and the loops of multi-samples only make sense on the card itself. */
  const onCard = computed(() => !!root.value && root.value === card.value);
  // The list is big (tens of thousands of files) and never mutated: no deep reactivity.
  const files = shallowRef<SampleFile[]>([]);
  const byRel = shallowRef(new Map<string, SampleFile>());
  const top = shallowRef<Entry[]>([]);
  const folders = shallowRef(new Map<string, FolderNode>());
  const listedFor = ref<string | null>(null);
  const listing = ref(false);
  /** Where the listing stands: the backend's two phases, then "Building the tree" here. */
  const listProgress = ref<ListProgress | null>(null);
  /** 0..100 while the total is known; null before. */
  const listPercent = computed<number | null>(() => {
    const p = listProgress.value;
    return p && p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : null;
  });
  const error = ref<string | null>(null);
  /** Lower-case paths used by a project, a .elmulti or a preset; null until read. */
  const used = shallowRef<Set<string> | null>(null);
  /** Lower-case paths a .elmulti or a project plays with loop-mode Forward. */
  const loopedByCard = shallowRef(new Set<string>());
  /** Headers read so far, by path. */
  const metas = shallowRef(new Map<string, SampleMeta>());

  const expanded = reactive(new Set<string>(["User"]));
  const query = ref("");
  /** The highlighted row: a folder or a file path. */
  const cursor = ref<string | null>(null);

  /** The file played last, whose waveform is shown. */
  const selected = ref<string | null>(null);
  const wave = shallowRef<Waveform | null>(null);
  const loadingWave = ref(false);
  const auditionError = ref<string | null>(null);
  const playing = ref(false);
  /** The preset armed for the computer keyboard, and its path; null while none is. */
  const armed = shallowRef<ArmedPreset | null>(null);
  const armedRel = ref<string | null>(null);
  const arming = ref(false);
  /** The setup of the preset shown (machine, FX, envelopes…), read alongside the arming. */
  const setup = shallowRef<PresetSetup | null>(null);
  const setupError = ref<string | null>(null);
  /** Octave shift of the computer keyboard (0: its first key is C3). */
  const octave = ref(0);
  /** Keys held down → the note each one started, so an octave change mid-chord still releases them. */
  const held = reactive(new Map<string, number>());
  const presetCount = computed(() => files.value.reduce((n, f) => n + (isPreset(f.rel) ? 1 : 0), 0));
  /** Repeat the sample being auditioned; switching it applies to the sound playing, no restart. */
  /** Loop forced on or off by the user for the session; null follows each sample's hint. */
  const loopOverride = ref<boolean | null>(null);
  /** Seconds into the sample being played, polled; null when silent. */
  const position = ref<number | null>(null);
  let poll: ReturnType<typeof setInterval> | null = null;
  /** Until then a silent playhead is not taken as the end: the audio thread may not have started the sound yet. */
  let graceUntil = 0;

  const searching = computed(() => query.value.trim().length >= 2);

  /** The lines shown: the unfolded tree, or the search results flat. */
  const rows = computed<Row[]>(() => {
    if (searching.value) {
      const q = query.value.trim().toLowerCase();
      const out: Row[] = [];
      for (const f of files.value) {
        if (f.rel.toLowerCase().includes(q)) {
          out.push({ key: f.rel, kind: "file", name: f.rel, depth: 0, file: f });
          if (out.length >= MAX_RESULTS) break;
        }
      }
      return out;
    }
    const out: Row[] = [];
    const walk = (n: FolderNode, depth: number) => {
      out.push({ key: n.rel, kind: "folder", name: n.name, depth, node: n });
      if (!expanded.has(n.rel)) return;
      for (const e of n.entries) {
        if (e.kind === "folder") walk(e.node, depth + 1);
        else out.push({ key: e.file.rel, kind: "file", name: e.name, depth: depth + 1, file: e.file });
      }
    };
    for (const e of top.value) {
      if (e.kind === "folder") walk(e.node, 0);
      else out.push({ key: e.file.rel, kind: "file", name: e.name, depth: 0, file: e.file });
    }
    return out;
  });
  const cursorRow = computed(() => rows.value.find((r) => r.key === cursor.value) ?? null);
  const cursorFolder = computed(() => (cursor.value ? folders.value.get(cursor.value) ?? null : null));

  let listening = false;
  /** The last waveform event for an audition not answered yet: a short sample can be fully decoded
   * before its `audition_sample` call returns. */
  let early: AuditionWave | null = null;
  const applyWave = (w: AuditionWave) => {
    if (wave.value && wave.value.token === w.token) wave.value = { ...wave.value, peaks: w.peaks, bands: w.bands, complete: w.done };
    else early = w;
  };
  /** Long samples play at once and decode meanwhile: their waveform fills in as they go. */
  async function ensureListener() {
    if (listening) return;
    listening = true;
    await api.onAuditionWave(applyWave);
    await api.onSamplesProgress((p) => {
      if (listing.value) listProgress.value = p;
    });
  }

  async function detect() {
    await ensureListener();
    await cardStore.init();
    if (root.value && listedFor.value !== root.value && !listing.value) await list();
  }

  /** Browses the card again (`null`) or a folder chosen by hand. */
  function setRoot(dir: string | null) {
    followsCard.value = dir === null || dir === card.value;
    chosen.value = followsCard.value ? null : dir;
  }

  watch(root, () => {
    stop();
    disarm();
    files.value = [];
    byRel.value = new Map();
    top.value = [];
    folders.value = new Map();
    metas.value = new Map();
    used.value = null;
    loopedByCard.value = new Set();
    listedFor.value = null;
    cursor.value = null;
    selected.value = null;
    wave.value = null;
    if (root.value) void list();
  });

  /** The folder browsed changed on disk (another program, a write of Tontools, the card put back): listed
   * again in place when the tool is on screen (folds, highlight and headers kept), else on its next opening. */
  watch(
    () => cardStore.indexChanged,
    (ch) => {
      if (!ch || ch.root !== root.value || listedFor.value !== root.value || listing.value) return;
      if (screen.value === "samples") void list(false, true);
      else listedFor.value = null;
    },
  );

  /** `fresh`: walk the folder again (Refresh) instead of reading the index kept since the last walk.
   * `quiet`: no progress shown (the index changed under a list on screen). */
  async function list(fresh = false, quiet = false) {
    const dir = root.value;
    if (!dir) return;
    if (!quiet) {
      listing.value = true;
      listProgress.value = null;
    }
    error.value = null;
    try {
      const found = await api.listSamples(dir, fresh);
      if (root.value !== dir) return;
      if (!quiet) {
        // Sorting tens of thousands of entries takes a moment: the phase is painted before it starts.
        listProgress.value = { phase: "Building the tree", done: 0, total: 0 };
        await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
        if (root.value !== dir) return;
      }
      // Headers of files gone or changed are read again when shown.
      const before = byRel.value;
      for (const f of found) {
        const old = before.get(f.rel);
        if (old && old.size !== f.size) metas.value.delete(f.rel);
      }
      const t = buildTree(found);
      files.value = found;
      byRel.value = new Map(found.map((f) => [f.rel, f]));
      top.value = t.top;
      folders.value = t.folders;
      listedFor.value = dir;
      if (!cursor.value || (!t.folders.has(cursor.value) && !byRel.value.has(cursor.value))) cursor.value = t.top[0] ? entryKey(t.top[0]) : null;
      if (!onCard.value) return;
      // Which samples are used takes a pass over every project: done in the background.
      api
        .usedSamples(dir)
        .then((u) => {
          if (root.value !== dir) return;
          used.value = new Set(u.used);
          loopedByCard.value = new Set(u.looped);
        })
        .catch(() => {});
    } catch (e) {
      error.value = String(e);
    } finally {
      if (!quiet) {
        listing.value = false;
        listProgress.value = null;
      }
    }
  }

  // Headers of the files on screen, read on demand (once per file).
  watch(rows, async (shown) => {
    const dir = root.value;
    const missing = shown.filter((r) => r.kind === "file" && !metas.value.has(r.key)).map((r) => r.key);
    for (let i = 0; i < missing.length && dir; i += 200) {
      try {
        const got = await api.sampleMetas(dir, missing.slice(i, i + 200));
        if (root.value !== dir) return;
        for (const m of got) metas.value.set(m.rel, m);
        triggerRef(metas);
      } catch {
        return;
      }
    }
  });

  const isUsed = (rel: string) => (used.value ? used.value.has(rel.toLowerCase()) : null);

  /** Highlights a row. As in Ableton Live's browser, any move stops the preview, and a file is
   * auditioned at once. */
  function pick(key: string) {
    cursor.value = key;
    if (byRel.value.has(key) && isPreset(key)) {
      stop();
      void arm(key);
    } else if (byRel.value.has(key)) void play(key);
    else stop();
  }

  /** A preset makes no sound when highlighted: its samples are loaded so the keyboard plays it. */
  async function arm(rel: string) {
    const dir = root.value;
    if (!dir) return;
    allOff();
    selected.value = rel;
    wave.value = null;
    auditionError.value = null;
    armed.value = null;
    armedRel.value = rel;
    arming.value = true;
    setup.value = null;
    setupError.value = null;
    api
      .presetSetup(dir, rel)
      .then((s) => {
        if (armedRel.value === rel) setup.value = s;
      })
      .catch((e) => {
        if (armedRel.value === rel) setupError.value = String(e);
      });
    try {
      const a = await api.armPreset(dir, rel);
      if (armedRel.value === rel) {
        armed.value = a;
        octave.value = bestOctave(a.pitches);
      }
    } catch (e) {
      if (armedRel.value === rel && !String(e).includes("superseded")) auditionError.value = String(e);
    } finally {
      if (armedRel.value === rel) arming.value = false;
    }
  }

  function disarm() {
    if (!armedRel.value) return;
    held.clear();
    armed.value = null;
    armedRel.value = null;
    arming.value = false;
    setup.value = null;
    api.disarmLive().catch(() => {});
  }
  // Moving off the armed preset (a fold, ← to the parent…) puts it away.
  watch(cursor, (k) => {
    if (armedRel.value && k !== armedRel.value) disarm();
  });

  /** The octave whose keys cover the most key zones (a drum kit's pads sit on C4…C5), the nearest to
   *  C3 among equals. */
  function bestOctave(pitches: number[]): number {
    let best = 0;
    let bestCount = -1;
    for (let o = -4; o <= 6; o++) {
      const base = BASE_NOTE + o * 12;
      if (base < 0 || base + 16 > 127) continue;
      const count = pitches.filter((p) => p >= base && p <= base + 16).length;
      if (count > bestCount || (count === bestCount && Math.abs(o) < Math.abs(best))) {
        best = o;
        bestCount = count;
      }
    }
    return best;
  }

  /** The preset shown is a drum kit (known from its listing before it is armed). */
  const isDrum = computed(() => (armed.value?.machine ?? (selected.value ? metas.value.get(selected.value)?.preset?.machine : null)) === "Subtracks");

  /** The note a key plays: on a kit, the pitch of its pad; else its place on the piano at the current
   *  octave. Null for a key that plays nothing (a black key or a missing pad on a kit). */
  function noteOf(code: string): number | null {
    if (isDrum.value) {
      const pad = DRUM_KEYS.indexOf(code);
      return pad < 0 ? null : armed.value?.pitches[pad] ?? null;
    }
    const offset = KEY_NOTES[code];
    return offset === undefined ? null : BASE_NOTE + octave.value * 12 + offset;
  }

  /** A key of the computer keyboard went down: true when it is one of the instrument's keys. */
  function keyDown(code: string): boolean {
    if (!armed.value) return false;
    // On a kit the piano keys that are not pads, and the octave keys, do nothing (but stay taken).
    if (isDrum.value && (code === OCTAVE_DOWN || code === OCTAVE_UP || KEY_NOTES[code] !== undefined) && !DRUM_KEYS.includes(code)) return true;
    if (code === OCTAVE_DOWN || code === OCTAVE_UP) {
      const next = octave.value + (code === OCTAVE_UP ? 1 : -1);
      if (BASE_NOTE + next * 12 >= 0 && BASE_NOTE + next * 12 + 16 <= 127) octave.value = next;
      return true;
    }
    if (KEY_NOTES[code] === undefined) return false;
    if (held.has(code)) return true; // auto-repeat
    const note = noteOf(code);
    if (note === null) return true;
    held.set(code, note);
    api.liveNote(note, LIVE_VELOCITY).catch(() => {});
    return true;
  }

  function keyUp(code: string) {
    const note = held.get(code);
    if (note === undefined) return;
    held.delete(code);
    // Another key may hold the same note (after an octave change): release it only when none does.
    if (![...held.values()].includes(note)) api.liveNote(note, 0).catch(() => {});
  }

  /** Releases every note: the window lost the focus, key-ups would be missed. */
  function allOff() {
    held.clear();
    if (armedRel.value) api.liveAllOff().catch(() => {});
  }

  /** The note a key plays at the current octave. */
  const keyNote = (offset: number) => BASE_NOTE + octave.value * 12 + offset;
  /** Whether the note of `code` is sounding. */
  const isDown = (code: string) => {
    const n = noteOf(code);
    return n !== null && [...held.values()].includes(n);
  };

  function toggle(rel: string) {
    stop();
    if (expanded.has(rel)) expanded.delete(rel);
    else expanded.add(rel);
  }

  /** ↑ / ↓ */
  function move(delta: number) {
    const list = rows.value;
    if (!list.length) return;
    const i = list.findIndex((r) => r.key === cursor.value);
    const next = list[Math.min(list.length - 1, Math.max(0, i < 0 ? 0 : i + delta))];
    if (next && next.key !== cursor.value) pick(next.key);
  }

  /** → : unfold a folder, or step into it when it already is. */
  function right() {
    const row = cursorRow.value;
    if (!row || row.kind !== "folder" || !row.node) return;
    stop();
    if (!expanded.has(row.key)) expanded.add(row.key);
    else if (row.node.entries.length) move(1);
  }

  /** ← : fold a folder, or go up to the parent folder. */
  function left() {
    const row = cursorRow.value;
    if (!row) return;
    stop();
    if (row.kind === "folder" && expanded.has(row.key)) expanded.delete(row.key);
    else if (!searching.value && parentOf(row.key)) cursor.value = parentOf(row.key);
  }

  /** Enter / Space: fold or unfold a folder, play or stop a file. */
  function activate() {
    const row = cursorRow.value;
    if (!row) return;
    if (row.kind === "folder") toggle(row.key);
    else if (isPreset(row.key)) return; // played from the keyboard
    else if (playing.value && selected.value === row.key) stop();
    else void play(row.key);
  }

  /** When the search is cleared, the tree opens on the file that was highlighted. */
  watch(searching, (on) => {
    if (on || !cursor.value) return;
    let p = parentOf(cursor.value);
    while (p) {
      expanded.add(p);
      p = parentOf(p);
    }
  });

  /** Why the sample shown loops or not when left to the automatic choice: its metadata, then a
   * multi-sample of the card looping it, then its name. */
  const loopHint = computed<LoopHint | null>(() => {
    const w = wave.value;
    const rel = selected.value;
    if (!w || !rel) return null;
    if (w.loop_hint?.source === "metadata") return w.loop_hint;
    if (loopedByCard.value.has(rel.toLowerCase())) return { looped: true, reason: "a multi-sample on the card loops it", source: "metadata" };
    return w.loop_hint;
  });
  const looped = computed(() => loopOverride.value ?? loopHint.value?.looped ?? false);
  watch(looped, (on) => api.setAuditionLoop(on).catch(() => {}));

  /** Loop button / L: forces the opposite of what plays, for the rest of the session. */
  function toggleLoop() {
    loopOverride.value = !looped.value;
  }

  /** Back to the automatic choice, applied to the sample playing. */
  function autoLoop() {
    loopOverride.value = null;
  }

  async function play(rel: string) {
    const dir = root.value;
    if (!dir) return;
    if (isPreset(rel)) return void arm(rel); // a preset is played from the keyboard
    selected.value = rel;
    wave.value = null;
    auditionError.value = null;
    loadingWave.value = true;
    try {
      const w = await api.auditionSample(dir, rel, WAVE_POINTS, loopOverride.value);
      if (selected.value !== rel) return; // another one was picked meanwhile
      wave.value = w;
      if (early?.token === w.token) applyWave(early);
      early = null;
      // The backend followed the file's own hint; a multi-sample looping it is only known here.
      const started = loopOverride.value ?? w.loop_hint?.looped ?? false;
      if (looped.value !== started) api.setAuditionLoop(looped.value).catch(() => {});
      playing.value = true;
      graceUntil = Date.now() + 300;
      startPolling();
    } catch (e) {
      // "superseded": the user moved on while it decoded, it was not played; nothing to show.
      if (selected.value === rel && !String(e).includes("superseded")) {
        wave.value = null;
        auditionError.value = String(e);
      }
    } finally {
      if (selected.value === rel) loadingWave.value = false;
    }
  }

  function startPolling() {
    if (poll) return;
    poll = setInterval(async () => {
      try {
        const p = await api.playbackPosition();
        position.value = p;
        if (p === null && !loadingWave.value && Date.now() > graceUntil) {
          playing.value = false;
          stopPolling();
        }
      } catch {
        position.value = null;
      }
    }, 50);
  }

  /** Plays the sample shown from `fraction` (0..1) of its length: a click in the waveform. */
  async function seek(fraction: number) {
    const w = wave.value;
    const rel = selected.value;
    if (!w || !rel || loadingWave.value) return;
    const secs = (Math.min(1, Math.max(0, fraction)) * w.frames) / w.sample_rate;
    try {
      await api.seekAudition(rel, secs, looped.value);
      position.value = secs;
      playing.value = true;
      graceUntil = Date.now() + 300;
      startPolling();
    } catch (e) {
      auditionError.value = String(e);
    }
  }

  function stopPolling() {
    if (poll) clearInterval(poll);
    poll = null;
    position.value = null;
  }

  /** Stops the sound, and any sample still decoding so it does not start afterwards. */
  function stop() {
    playing.value = false;
    loadingWave.value = false;
    stopPolling();
    api.stopAudition().catch(() => {});
  }

  return {
    card, root, followsCard, onCard, setRoot, files, byRel, top, folders, listedFor, listing, listProgress, listPercent, error, used, metas, expanded, query, cursor, selected, wave, loadingWave,
    auditionError, playing, loopOverride, loopHint, looped, toggleLoop, autoLoop, position, searching, rows, cursorRow, cursorFolder,
    presetCount, armed, armedRel, arming, setup, setupError, octave, held, keyDown, keyUp, allOff, keyNote, isDrum, noteOf, isDown, disarm,
    detect, list, isUsed, pick, toggle, move, right, left, activate, play, seek, stop,
  };
});
