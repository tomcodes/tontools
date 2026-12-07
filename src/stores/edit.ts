import { defineStore } from "pinia";
import { computed, ref, shallowRef, toRaw, watch } from "vue";
import { api, editApi } from "../api";
import type { ArmedEdit, EditArmProgress, Envelope, LoopPointPlay, Level, Tuning, Playhead, ElMulti, KeyZone, LoopSuggestion, SampleSlot, VelocityLayer, WavInfo } from "../types";

/** The velocity the keyboard plays when a multi-sample opens. */
const DEFAULT_VELOCITY = 100;

export const useEditStore = defineStore("edit", () => {
  const path = ref<string | null>(null);
  const dir = ref<string | null>(null);
  const multi = ref<ElMulti | null>(null);
  const zoneIdx = ref(0);
  /** The sample slot shown: layer and slot of the current zone. */
  const layerIdx = ref(0);
  const slotIdx = ref(0);
  /** The multi-sample as armed on the live output for the keyboard (null: not armed yet). */
  const armed = ref<ArmedEdit | null>(null);
  const armError = ref<string | null>(null);
  /** The .elmulti being read. */
  const opening = ref(false);
  /** The samples being decoded for the keyboard (the first arming of a file; later ones find them decoded). */
  const arming = ref<EditArmProgress | null>(null);
  api.onEditArmProgress((p) => (arming.value = p.done < p.total ? p : null));
  /** Voices of the live instrument sounding, polled while Edit is open. */
  const playheads = ref<Playhead[]>([]);
  /** The amp envelope the notes are heard through (listening only, never written to the .elmulti). */
  const ENVELOPE_KEY = "tontools.editEnvelope";
  const envelope = ref<Envelope>({ delay: 0, attack: 0.005, hold: 0, decay: 0, sustain: 1, release: 0.4, ...JSON.parse(localStorage.getItem(ENVELOPE_KEY) ?? "{}") });
  watch(envelope, (e) => {
    localStorage.setItem(ENVELOPE_KEY, JSON.stringify(e));
    scheduleArm();
  });
  /** "Follow the keyboard": each new note shows the sample slot it plays. */
  const FOLLOW_KEY = "tontools.editFollow";
  const follow = ref(localStorage.getItem(FOLLOW_KEY) !== "0");
  watch(follow, (f) => localStorage.setItem(FOLLOW_KEY, f ? "1" : "0"));
  /** "Match the timbre": Find Loop also wants both ends equally bright, and blends them over a long
   *  crossfade when they cannot be (a sound that keeps evolving). On by default. */
  const TIMBRE_KEY = "tontools.editMatchTimbre";
  const matchTimbre = ref(localStorage.getItem(TIMBRE_KEY) !== "0");
  watch(matchTimbre, (f) => localStorage.setItem(TIMBRE_KEY, f ? "1" : "0"));
  /** "Shortest loop" (s): Find Loop looks for loops at least this long (a short loop is heard repeating);
   *  when the held part is too short, the longest it allows. 2 s by default. */
  const MIN_LOOP_KEY = "tontools.editMinLoop";
  const stored = parseFloat(localStorage.getItem(MIN_LOOP_KEY) ?? "");
  const minLoop = ref(Number.isFinite(stored) && stored >= 0 ? stored : 2);
  watch(minLoop, (v) => localStorage.setItem(MIN_LOOP_KEY, String(v)));
  /** The slot played by Play or Hear the loop through the audio player, to draw its playhead. */
  let auditioned: { slot: SampleSlot; held: number | null; rate: number } | null = null;
  const auditionFrame = ref<number | null>(null);
  /** "Loop point": the slot whose loop point plays over and over, where, and the frame heard now. */
  const loopPoint = shallowRef<{ slot: SampleSlot; play: LoopPointPlay; rate: number } | null>(null);
  const loopPointFrame = ref<number | null>(null);
  const error = ref<string | null>(null);
  const saved = ref<string | null>(null);
  const dirty = ref(false);
  const sampleInfos = ref<Record<string, WavInfo>>({});
  const applyToAllZones = ref(true);
  /** Find Loop's (or Apply this loop's) last answer per sample slot: the loop it wrote, or null when the sound
   *  has no held part. Keyed by the slot itself (raw object), not its file: several slots may share one file. */
  const loopResults = shallowRef(new Map<SampleSlot, LoopSuggestion | null>());
  /** Find loops for every slot, while it runs. */
  const findingLoops = ref<{ done: number; total: number } | null>(null);
  const loopError = ref<string | null>(null);
  /** Sample slots (raw objects) whose loop was changed by hand since the multi-sample was opened (Find Loop
   *  clears the mark). By slot, not file: a multi-sample may play one file from many slots. */
  const manual = shallowRef(new Set<SampleSlot>());
  const isManual = (s: SampleSlot) => manual.value.has(toRaw(s));
  const resultOf = (s: SampleSlot) => loopResults.value.get(toRaw(s));
  const hasResult = (s: SampleSlot) => loopResults.value.has(toRaw(s));

  const zones = computed<KeyZone[]>(() => multi.value?.["key-zones"] ?? []);
  const zone = computed<KeyZone | null>(() => zones.value[zoneIdx.value] ?? null);
  const layerCount = computed(() => zone.value?.["velocity-layers"].length ?? 0);
  const layer = computed<VelocityLayer | null>(() => zone.value?.["velocity-layers"][layerIdx.value] ?? null);
  const slot = computed<SampleSlot | null>(() => layer.value?.["sample-slots"][slotIdx.value] ?? null);
  /** A zone's layers in velocity order, softest first, as file indexes. Files written by Tontools list them
   *  that way, others loudest first: the sampler picks a layer by its threshold whatever the order, so Edit
   *  reads them by threshold too (rows, keyboard velocity, arrows, threshold handles) and keeps the file's order. */
  function sortLayers(z: KeyZone): number[] {
    return z["velocity-layers"].map((_, i) => i).sort((a, b) => z["velocity-layers"][a].velocity - z["velocity-layers"][b].velocity || a - b);
  }
  /** Each zone's order, made again only when a threshold or the zones change (asked for in every grid cell,
   *  key and playhead: sorting each time froze the screen while notes played on a big multi-sample). */
  const orders = computed(() => new Map(zones.value.map((z) => [toRaw(z), sortLayers(z)])));
  function order(z: KeyZone): number[] {
    return orders.value.get(toRaw(z)) ?? sortLayers(z);
  }
  /** Position of file layer `li` in velocity order (0 = softest). */
  const rankOf = (z: KeyZone, li: number) => Math.max(0, order(z).indexOf(li));
  /** File index of the layer at position `rank` in velocity order. */
  const atRank = (z: KeyZone, rank: number): number | undefined => order(z)[rank];
  /** The shown layer's position in velocity order. */
  const layerRank = computed(() => (zone.value ? rankOf(zone.value, layerIdx.value) : 0));
  /** The shown zone's layers, softest first. */
  const sortedLayers = computed<VelocityLayer[]>(() => (zone.value ? order(zone.value).map((i) => zone.value!["velocity-layers"][i]) : []));
  /** Velocity the keyboard plays: 100 when the shown layer takes it (the one shown when a file opens), else the
   *  middle of the shown layer's range (its threshold up to the next one), so its notes reach that layer. */
  const keyVelocity = computed(() => {
    const layers = sortedLayers.value;
    const l = layers[layerRank.value];
    if (!l) return 100;
    const lo = Math.max(1, Math.round(l.velocity * 127));
    const next = layers[layerRank.value + 1];
    const hi = next ? Math.max(lo, Math.round(next.velocity * 127) - 1) : 127;
    return (layerRank.value === 0 || lo <= DEFAULT_VELOCITY) && DEFAULT_VELOCITY <= hi ? DEFAULT_VELOCITY : Math.round((lo + hi) / 2);
  });
  /** The layer of `z` velocity 100 plays, as the sampler picks it: the highest threshold at or under it, else the softest. */
  function layerForDefault(z: KeyZone | undefined): number {
    if (!z) return 0;
    const ord = order(z);
    let best = ord[0] ?? 0;
    for (const i of ord) if (z["velocity-layers"][i].velocity <= DEFAULT_VELOCITY / 127) best = i;
    return best;
  }

  function select(zi: number, li: number, si = 0) {
    zoneIdx.value = zi;
    layerIdx.value = li;
    slotIdx.value = si;
  }
  const allSlots = computed<SampleSlot[]>(() => zones.value.flatMap((z) => z["velocity-layers"].flatMap((l) => l["sample-slots"])));
  const loopedCount = computed(() => allSlots.value.filter((s) => s["loop-mode"] === "Forward").length);
  /** What the last Find Loop runs gave, over the slots of the multi-sample. */
  const loopSummary = computed(() => {
    const out = { good: 0, fair: 0, poor: 0, none: 0, total: 0 };
    for (const s of allSlots.value) {
      if (!hasResult(s)) continue;
      const r = resultOf(s);
      out.total++;
      if (r) out[r.quality]++;
      else out.none++;
    }
    return out;
  });

  async function load(p: string) {
    opening.value = true;
    try {
      const loaded = await editApi.loadElmulti(p);
      path.value = loaded.path;
      dir.value = loaded.dir;
      multi.value = loaded.multi;
      select(0, layerForDefault(loaded.multi["key-zones"][0]));
      armed.value = null;
      armError.value = null;
      error.value = null;
      saved.value = null;
      dirty.value = false;
      sampleInfos.value = {};
      loopResults.value = new Map();
      manual.value = new Set();
      tuning.value = new Map();
      levels.value = new Map();
      baseline.value = JSON.stringify(loaded.multi);
      comparing.value = false;
      history.value = [JSON.stringify(loaded.multi)];
      historyAt.value = 0;
      loopError.value = null;
    } catch (e) {
      error.value = String(e);
    } finally {
      opening.value = false;
    }
  }

  function samplePath(slot: SampleSlot) {
    return `${dir.value}/${slot.sample}`;
  }

  async function infoFor(slot: SampleSlot): Promise<WavInfo | null> {
    const key = slot.sample;
    if (sampleInfos.value[key]) return sampleInfos.value[key];
    try {
      const info = await editApi.sampleInfo(samplePath(slot));
      sampleInfos.value = { ...sampleInfos.value, [key]: info };
      return info;
    } catch {
      return null;
    }
  }

  /** The loop of `slot` was changed by hand (a handle dragged, a field typed). */
  function markManual(slot: SampleSlot) {
    if (!isManual(slot)) manual.value = new Set(manual.value).add(toRaw(slot));
    touch();
  }

  // ---- Tuning ----
  // "Check tuning" measures each key zone (its loudest layer's first slot) and shows how far it is from its key
  // center; nothing changes until the user retunes a zone (a detuned sound may be wanted). Keyed by the zone
  // object (raw).
  const TUNE_FROM_CENTS = 5;
  const tuning = shallowRef(new Map<KeyZone, Tuning | null>());
  /** Each key zone's level, measured on the same slot as its tuning. */
  const levels = shallowRef(new Map<KeyZone, Level | null>());
  const checkingTuning = ref<{ done: number; total: number } | null>(null);
  const tuningOf = (z: KeyZone) => tuning.value.get(toRaw(z));
  const hasTuning = (z: KeyZone) => tuning.value.has(toRaw(z));
  /** A measure worth trusting: most windows agree. */
  const tuningSure = (t: Tuning) => t.clarity >= 0.75;
  async function checkTuning() {
    if (checkingTuning.value) return;
    const todo = zones.value.slice();
    checkingTuning.value = { done: 0, total: todo.length };
    const found = new Map<KeyZone, Tuning | null>();
    const loud = new Map<KeyZone, Level | null>();
    let next = 0;
    const worker = async () => {
      while (next < todo.length) {
        const z = todo[next++];
        // The loudest layer: the highest threshold, wherever the file lists it.
        const s = z["velocity-layers"][order(z).at(-1) ?? 0]?.["sample-slots"][0];
        let t: Tuning | null = null;
        let l: Level | null = null;
        if (s?.sample) {
          const p = samplePath(s);
          const [ts, te] = [s["trim-start"] ?? null, s["trim-end"] ?? null];
          [t, l] = await Promise.all([
            editApi.measureTuning(p, ts, te, z["key-center"]).catch(() => null),
            editApi.measureLevel(p, ts, te).catch(() => null),
          ]);
        }
        found.set(toRaw(z), t);
        loud.set(toRaw(z), l);
        if (checkingTuning.value) checkingTuning.value = { ...checkingTuning.value, done: checkingTuning.value.done + 1 };
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    tuning.value = found;
    levels.value = loud;
    checkingTuning.value = null;
  }
  /** From this many dB louder or softer than its neighbours, a key zone is pointed out. */
  const LEVEL_OFF_DB = 3;
  const levelOf = (z: KeyZone) => levels.value.get(toRaw(z)) ?? null;
  /** How much louder (+) or softer (−) `z` plays than the key zones around it (two each side, their median), dB. */
  function levelOff(z: KeyZone): number | null {
    const zs = zones.value;
    const i = zs.indexOf(z);
    const own = levelOf(z);
    if (i < 0 || !own) return null;
    const around = [i - 2, i - 1, i + 1, i + 2]
      .map((j) => (zs[j] ? levelOf(zs[j]) : null))
      .filter((l): l is Level => !!l)
      .map((l) => l.rms_db)
      .sort((a, b) => a - b);
    if (!around.length) return null;
    const m = around.length % 2 ? around[(around.length - 1) / 2] : (around[around.length / 2 - 1] + around[around.length / 2]) / 2;
    return own.rms_db - m;
  }
  const levelOutliers = computed(() => zones.value.filter((z) => Math.abs(levelOff(z) ?? 0) >= LEVEL_OFF_DB));
  /** How far `z` sounds from its key center as it is now (cents, + = sharp), null when not measured. Derived
   *  from the pitch measured, so it follows a retune, an undo or a key center typed by hand. */
  function centsOf(z: KeyZone): number | null {
    const t = tuningOf(z);
    return t ? (t.pitch - z["key-center"]) * 100 : null;
  }
  /** Zones measured surely and off by TUNE_FROM_CENTS or more. */
  const detuned = computed(() =>
    zones.value.filter((z) => {
      const t = tuningOf(z);
      const c = centsOf(z);
      return !!t && c !== null && tuningSure(t) && Math.abs(c) >= TUNE_FROM_CENTS;
    }),
  );
  /** Sets `z`'s key center to the pitch measured (two decimals). */
  function retune(z: KeyZone) {
    const t = tuningOf(z);
    if (!t) return;
    z["key-center"] = Math.round(t.pitch * 100) / 100;
    touch();
  }
  function retuneAll() {
    void batch(async () => detuned.value.forEach(retune));
  }

  // ---- Compare with the original ----
  // The keyboard plays either the multi-sample on screen or the one last opened / saved, to hear what the
  // edits changed on the same notes.
  const baseline = ref<string | null>(null);
  const comparing = ref(false);
  watch(comparing, () => scheduleArm(0));

  // ---- Undo / redo ----
  // Snapshots of the multi-sample (JSON) taken once it has been still for a moment, so a drag or a typed value
  // is one step; a batch (Find loops for every slot, a copied loop) records one step when it ends. Undoing
  // writes the snapshot back into the same objects, so the selection, marks and results keep their slots.
  const HISTORY_MAX = 200;
  const history = shallowRef<string[]>([]);
  const historyAt = ref(-1);
  let historyTimer: ReturnType<typeof setTimeout> | null = null;
  let batching = 0;
  function record() {
    if (!multi.value || batching) return;
    const snap = JSON.stringify(toRaw(multi.value));
    if (history.value[historyAt.value] === snap) return;
    const next = [...history.value.slice(0, historyAt.value + 1), snap].slice(-HISTORY_MAX);
    history.value = next;
    historyAt.value = next.length - 1;
  }
  watch(
    multi,
    () => {
      if (historyTimer) clearTimeout(historyTimer);
      historyTimer = setTimeout(record, 400);
    },
    { deep: true },
  );
  async function batch<T>(run: () => Promise<T>): Promise<T> {
    batching++;
    try {
      return await run();
    } finally {
      batching--;
      record();
    }
  }
  /** `target` made equal to `source` in place (same objects kept where the shapes match). */
  function assignInPlace(target: any, source: any): any {
    if (Array.isArray(target) && Array.isArray(source)) {
      target.length = Math.min(target.length, source.length);
      source.forEach((v, i) => (target[i] = i < target.length ? assignInPlace(target[i], v) : v));
      return target;
    }
    if (target && source && typeof target === "object" && typeof source === "object" && !Array.isArray(source)) {
      for (const k of Object.keys(target)) if (!(k in source)) delete target[k];
      for (const k of Object.keys(source)) target[k] = k in target ? assignInPlace(target[k], source[k]) : source[k];
      return target;
    }
    return source;
  }
  function restore(at: number) {
    if (!multi.value || at < 0 || at >= history.value.length) return;
    if (historyTimer) clearTimeout(historyTimer);
    historyAt.value = at;
    assignInPlace(multi.value, JSON.parse(history.value[at]));
    touch();
    const zs = zones.value;
    if (zoneIdx.value >= zs.length) zoneIdx.value = Math.max(0, zs.length - 1);
  }
  const canUndo = computed(() => historyAt.value > 0);
  const canRedo = computed(() => historyAt.value < history.value.length - 1);
  function undo() {
    record();
    if (canUndo.value) restore(historyAt.value - 1);
  }
  function redo() {
    if (canRedo.value) restore(historyAt.value + 1);
  }

  function touch() {
    dirty.value = true;
    saved.value = null;
  }

  /** Sets the lower bound (0..127) of the layer at position `rank` (velocity order, 0 = softest, which stays
   *  at 0) of the current zone, and of the same position in every zone with the same layer count when
   *  `applyToAllZones` is on. Clamped between its neighbours in velocity order. */
  function setThreshold(rank: number, value127: number) {
    const z = zone.value;
    if (!z || rank === 0) return;
    const targets = applyToAllZones.value
      ? zones.value.filter((k) => k["velocity-layers"].length === layerCount.value)
      : [z];
    for (const k of targets) {
      const layers = order(k).map((i) => k["velocity-layers"][i]);
      if (!layers[rank]) continue;
      const lo = Math.round(layers[rank - 1].velocity * 127) + 1;
      const hi = rank + 1 < layers.length ? Math.round(layers[rank + 1].velocity * 127) - 1 : 127;
      const v = Math.min(hi, Math.max(lo, Math.round(value127)));
      layers[rank].velocity = Math.round((v / 127) * 1e7) / 1e7;
    }
    touch();
  }

  /** Overwrites the .elmulti that was opened. */
  async function save() {
    if (!path.value || !multi.value) return;
    try {
      await editApi.saveElmulti(path.value, multi.value);
      saved.value = path.value;
      dirty.value = false;
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
  }

  /** Saves a new .elmulti called `name` next to the one opened (the original untouched), then goes on
   *  editing the new one. Throws the reason it was refused (name taken, read-only card…). */
  async function saveAs(name: string) {
    if (!path.value || !multi.value) return;
    const p = await editApi.saveElmultiAs(path.value, name, multi.value);
    path.value = p;
    multi.value.name = name.trim();
    saved.value = p;
    dirty.value = false;
    error.value = null;
  }

  function play(slot: SampleSlot) {
    loopPoint.value = null;
    api.playSample(samplePath(slot));
    startAudition(slot, null);
  }
  function startAudition(slot: SampleSlot, held: number | null) {
    const info = sampleInfos.value[slot.sample];
    auditioned = info ? { slot, held, rate: info.sample_rate } : null;
    auditionFrame.value = null;
    auditionSeen = false;
  }
  let auditionSeen = false;

  /** The frame of the sample heard `t` seconds into a note held `held` seconds (null: played through once),
   *  following the slot's loop as `SlotPlayer` does. */
  function frameAt(slot: SampleSlot, rate: number, held: number | null, t: number): number {
    const start = slot["trim-start"] ?? 0;
    let f = start + t * rate;
    const ls = slot["loop-start"];
    const le = slot["loop-end"];
    if (held === null || slot["loop-mode"] !== "Forward" || ls === undefined || le === undefined || le <= ls) return f;
    const wrap = (x: number) => (x >= le ? ls + ((x - ls) % (le - ls)) : x);
    if (t <= held || slot["keep-looping-on-release"]) return wrap(f);
    // Released: the loop is left where the playhead was, then the sample plays on.
    return wrap(start + held * rate) + (t - held) * rate;
  }

  /** Polls the voices (cursors, Follow the keyboard) and the audio player's position. */
  let poll: ReturnType<typeof setInterval> | null = null;
  let lastId = 0;
  async function tick() {
    try {
      const heads = await api.livePlayheads();
      if (heads.length || playheads.value.length) playheads.value = heads;
      const newest = heads.reduce<Playhead | null>((a, h) => (!a || h.id > a.id ? h : a), null);
      if (newest && newest.id > lastId) {
        lastId = newest.id;
        if (follow.value && zones.value[newest.zone]?.["velocity-layers"][newest.layer]) select(newest.zone, newest.layer, newest.slot);
      }
      const lp = loopPoint.value;
      if (lp) {
        const t = await api.playbackPosition();
        const { start_frame, pre_secs, post_secs } = lp.play;
        const ls = lp.slot["loop-start"] ?? 0;
        loopPointFrame.value =
          t === null || t >= pre_secs + post_secs ? null : t < pre_secs ? start_frame + t * lp.rate : ls + (t - pre_secs) * lp.rate;
      }
      if (auditioned) {
        const t = await api.playbackPosition();
        if (t === null) {
          // Not started yet, or ended.
          if (auditionSeen) {
            auditioned = null;
            auditionFrame.value = null;
          }
        } else {
          auditionSeen = true;
          auditionFrame.value = auditioned ? frameAt(auditioned.slot, auditioned.rate, auditioned.held, t) : null;
        }
      }
    } catch {
      /* the next tick tries again */
    }
  }

  /** Playheads to draw on the slot shown: the live voices playing it, and Play / Hear the loop. */
  const cursors = computed(() => {
    const out = playheads.value
      .filter((h) => h.zone === zoneIdx.value && h.layer === layerIdx.value && h.slot === slotIdx.value)
      .map((h) => ({ frame: h.frame, level: h.level }));
    if (auditioned && auditioned.slot === slot.value && auditionFrame.value !== null) out.push({ frame: auditionFrame.value, level: 1 });
    if (loopPoint.value && loopPoint.value.slot === slot.value && loopPointFrame.value !== null) out.push({ frame: loopPointFrame.value, level: 1 });
    return out;
  });

  /** Looks for a loop in `slot`'s sample and writes it into the slot (loop mode Forward); a sound without a
   * held part is left as it is. Saved only with Save. */
  async function findLoop(slot: SampleSlot) {
    const s = await editApi.findLoop(samplePath(slot), slot["trim-start"] ?? null, slot["trim-end"] ?? null, matchTimbre.value, minLoop.value);
    loopResults.value = new Map(loopResults.value).set(toRaw(slot), s);
    if (s && isManual(slot)) {
      const next = new Set(manual.value);
      next.delete(toRaw(slot));
      manual.value = next;
    }
    if (!s) return;
    slot["loop-mode"] = "Forward";
    slot["loop-start"] = s.loop_start;
    slot["loop-end"] = s.loop_end;
    slot["loop-crossfade"] = s.loop_crossfade;
    touch();
  }

  /** Find Loop on every slot, three at a time; `replace`: also the slots that already loop. */
  function findAllLoops(replace: boolean) {
    return batch(() => findAllLoopsNow(replace));
  }
  async function findAllLoopsNow(replace: boolean) {
    if (findingLoops.value) return;
    const todo = allSlots.value.filter((s) => replace || s["loop-mode"] !== "Forward");
    findingLoops.value = { done: 0, total: todo.length };
    loopError.value = null;
    let next = 0;
    let failed = 0;
    const worker = async () => {
      while (next < todo.length) {
        const slot = todo[next++];
        try {
          await findLoop(slot);
        } catch {
          failed++;
        }
        if (findingLoops.value) findingLoops.value = { ...findingLoops.value, done: findingLoops.value.done + 1 };
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    findingLoops.value = null;
    if (failed) loopError.value = `${failed} sample(s) could not be read.`;
  }

  /** The other sample slots the shown slot's loop can be carried over to: its key zone's, or every one. */
  function loopTargets(scope: "zone" | "all"): SampleSlot[] {
    const src = slot.value;
    const pool = scope === "zone" ? (zone.value ? [zone.value] : []) : zones.value;
    return pool.flatMap((z) => z["velocity-layers"].flatMap((l) => l["sample-slots"])).filter((s) => s !== src && s.sample);
  }

  /** Carries the loop of the slot shown over to other slots (the same note at other velocities, or other notes
   *  rendered with the same timing), each point moved onto that sample's nearest zero crossing and the match
   *  scored; `keepManual`: the slots whose loop was set by hand are left alone. Six at a time. */
  function applyLoopTo(scope: "zone" | "all", keepManual = false) {
    return batch(() => applyLoopToNow(scope, keepManual));
  }
  async function applyLoopToNow(scope: "zone" | "all", keepManual = false): Promise<{ applied: number; poor: number; skipped: number }> {
    const src = slot.value;
    const out = { applied: 0, poor: 0, skipped: 0 };
    if (!src || src["loop-mode"] !== "Forward" || src["loop-start"] === undefined || src["loop-end"] === undefined) return out;
    const [ls, le, xf] = [src["loop-start"], src["loop-end"], src["loop-crossfade"] ?? 0];
    const targets = loopTargets(scope).filter((t) => !(keepManual && isManual(t)));
    const found = new Map<SampleSlot, LoopSuggestion | null>();
    let next = 0;
    const worker = async () => {
      while (next < targets.length) {
        const t = targets[next++];
        try {
          const r = await editApi.fitLoop(samplePath(t), t["trim-start"] ?? null, t["trim-end"] ?? null, ls, le, xf, matchTimbre.value);
          if (!r) {
            out.skipped++;
            continue;
          }
          t["loop-mode"] = "Forward";
          t["loop-start"] = r.loop_start;
          t["loop-end"] = r.loop_end;
          t["loop-crossfade"] = r.loop_crossfade;
          if (src["keep-looping-on-release"] !== undefined) t["keep-looping-on-release"] = src["keep-looping-on-release"];
          found.set(toRaw(t), r);
          out.applied++;
          if (r.quality === "poor") out.poor++;
        } catch {
          out.skipped++;
        }
      }
    };
    await Promise.all(Array.from({ length: 6 }, worker));
    if (found.size) {
      loopResults.value = new Map([...loopResults.value, ...found]);
      // Carried over from the slot shown: no longer a loop set by hand.
      const next = new Set(manual.value);
      for (const t of found.keys()) next.delete(t);
      manual.value = next;
    }
    if (out.applied) touch();
    return out;
  }

  /** The cells sounding now ("zone-layer" → loudest level), to light them in the grid. */
  /** Replaced only when a cell lights, goes out or its level moves by a tenth: the playheads change every 30 ms
   *  while notes play, and the whole grid is drawn again each time this changes. */
  const sounding = shallowRef(new Map<string, number>());
  let soundingKey = "";
  watch(playheads, (heads) => {
    const m = new Map<string, number>();
    for (const h of heads) {
      const k = `${h.zone}-${h.layer}`;
      m.set(k, Math.max(m.get(k) ?? 0, Math.round(h.level * 10) / 10));
    }
    const key = [...m].map(([k, v]) => `${k}:${v}`).sort().join(",");
    if (key !== soundingKey) {
      soundingKey = key;
      sounding.value = m;
    }
  });

  /** A note held 4 s on `slot` as it is now (its loop, saved or not). */
  function playHeld(slot: SampleSlot) {
    loopPoint.value = null;
    void editApi.playHeld(samplePath(slot), toRaw(slot), 4, { ...envelope.value });
    startAudition(slot, 4);
  }

  /** Plays `slot`'s loop point over and over (2 s before the loop end, the wrap, 2 s after the loop start)
   *  until stopped or another sound plays; a slot without a loop stops it. Played again shortly after the
   *  loop changes, so moving S, E or X is heard. */
  async function hearLoopPoint(slot: SampleSlot) {
    const info = sampleInfos.value[slot.sample] ?? (await infoFor(slot));
    auditioned = null;
    auditionFrame.value = null;
    const play = await editApi.playLoopPoint(samplePath(slot), JSON.parse(JSON.stringify(toRaw(slot))));
    if (!play) return stopLoopPoint();
    loopPoint.value = { slot, play, rate: info?.sample_rate ?? 48000 };
  }
  function stopLoopPoint() {
    loopPoint.value = null;
    loopPointFrame.value = null;
    api.stopPlayback().catch(() => {});
  }
  let loopPointTimer: ReturnType<typeof setTimeout> | null = null;
  watch(
    () => {
      const s = loopPoint.value?.slot;
      return s ? [s["loop-mode"], s["loop-start"], s["loop-end"], s["loop-crossfade"]].join() : null;
    },
    (now, before) => {
      if (!now || !before || now === before) return;
      if (loopPointTimer) clearTimeout(loopPointTimer);
      loopPointTimer = setTimeout(() => loopPoint.value && void hearLoopPoint(loopPoint.value.slot), 150);
    },
  );

  /** The keyboard plays the multi-sample as it is on screen: armed on load, armed again shortly after each
   *  change (loops, thresholds), the instrument swapped without a gap. */
  let armTimer: ReturnType<typeof setTimeout> | null = null;
  let active = false;
  /** At most one arm every `delay` ms, also while a handle is being dragged: the loop is heard as it moves. */
  function scheduleArm(delay = 60) {
    if (armTimer) return;
    armTimer = setTimeout(arm, delay);
  }
  async function arm() {
    armTimer = null;
    const d = dir.value;
    const m = multi.value;
    if (!active || !d || !m) return;
    try {
      const played = comparing.value && baseline.value ? baseline.value : JSON.stringify(toRaw(m));
      armed.value = await editApi.armElmulti(d, JSON.parse(played), { ...envelope.value });
      armError.value = null;
    } catch (e) {
      if (!String(e).includes("superseded")) armError.value = String(e);
    } finally {
      arming.value = null;
    }
  }
  watch(multi, () => scheduleArm(), { deep: true });
  /** The Edit screen opened / closed: the keyboard works only while it is shown. */
  function activate() {
    active = true;
    if (armTimer) clearTimeout(armTimer);
    armTimer = null;
    scheduleArm(0);
    poll ??= setInterval(tick, 30);
  }
  function deactivate() {
    active = false;
    if (loopPoint.value) stopLoopPoint();
    if (poll) clearInterval(poll);
    poll = null;
    playheads.value = [];
    auditioned = null;
    auditionFrame.value = null;
    if (armTimer) clearTimeout(armTimer);
    armed.value = null;
    api.disarmLive().catch(() => {});
  }

  return {
    opening, arming, levels, levelOf, levelOff, levelOutliers, comparing, tuning, checkingTuning, tuningOf, hasTuning, centsOf, tuningSure, checkTuning, detuned, retune, retuneAll, undo, redo, canUndo, canRedo, loopPoint, hearLoopPoint, stopLoopPoint,
    path, dir, multi, zoneIdx, zone, zones, layerCount, error, saved, dirty, applyToAllZones,
    layerIdx, slotIdx, layer, slot, keyVelocity, order, rankOf, atRank, layerRank, sortedLayers, select, armed, armError, activate, deactivate, follow, matchTimbre, minLoop, cursors, envelope, manual, isManual, resultOf, hasResult, markManual, applyLoopTo, loopTargets, sounding,
    loopResults, findingLoops, loopError, loopedCount, loopSummary,
    load, infoFor, samplePath, touch, setThreshold, save, saveAs, play, findLoop, findAllLoops, playHeld,
  };
});
