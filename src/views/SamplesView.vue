<script setup lang="ts">
import { ChevronDown, ChevronRight, Drum, FileAudio, Folder, FolderOpen, KeyboardMusic, LoaderCircle, Minus, Play, Plus, RefreshCw, Repeat, Search, Square } from "lucide-vue-next";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { DRUM_KEYS, KEY_NOTES, LIVE_VELOCITY, OCTAVE_DOWN, OCTAVE_UP, WAVE_POINTS, isPreset, useSamplesStore } from "../stores/samples";
import { useCardStore } from "../stores/card";
import { shortName, useMidiStore } from "../stores/midi";
import NoCard from "../components/NoCard.vue";
import SdCardIcon from "../components/SdCardIcon.vue";
import { formatBytes, formatDuration, noteName } from "../format";
import type { SetupSection } from "../types";

const store = useSamplesStore();
const card = useCardStore();
const listEl = ref<HTMLElement | null>(null);

const fileName = (rel: string) => rel.split("/").pop() ?? rel;
const folderOf = (rel: string) => rel.split("/").slice(0, -1).join("/");
/** Short samples get hundredths of a second: most of the card is under ten seconds. */
const lengthText = (s: number | null) => (s === null ? "" : s < 10 ? `${s.toFixed(2)} s` : formatDuration(s));
function seconds(rel: string): number | null {
  const m = store.metas.get(rel)?.meta;
  return m && m.frames !== null ? m.frames / m.sample_rate : null;
}
/** What the right-hand column of a row shows: the length of a sample, the machine of a preset. */
function rowInfo(rel: string): string {
  if (!isPreset(rel)) return lengthText(seconds(rel));
  return store.metas.get(rel)?.preset?.machine ?? "";
}
const rootLabel = (name: string) => (store.onCard && name === "Elektron" ? "Elektron (factory library)" : name);

async function pickRoot() {
  const dir = await open({ directory: true, title: "Folder of samples to browse" });
  if (typeof dir === "string") store.setRoot(dir);
}

const loopTitle = computed(() =>
  store.loopOverride !== null
    ? `Loop forced ${store.loopOverride ? "on" : "off"} (L). Back to auto from the details below.`
    : `Loop chosen automatically${store.loopHint ? `: ${store.loopHint.reason}` : ""}. Click (or L) to force it.`,
);

const selectedFile = computed(() => (store.selected ? store.byRel.get(store.selected) ?? null : null));
const selectedMeta = computed(() => (store.selected ? store.metas.get(store.selected)?.meta ?? null : null));
const selectedIsPreset = computed(() => !!store.selected && isPreset(store.selected));

/** The on-screen keyboard of a preset: one key per computer key, C to E (17 keys), black keys over
 *  the white ones; on a drum kit, 8 pads. Positions in percent of the width. */
const WHITE = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16];
const pianoKeys = computed(() => {
  if (store.isDrum) return DRUM_KEYS.map((code, i) => ({ code, offset: i, black: false, left: i * 12.5, width: 12.5 }));
  const w = 100 / WHITE.length;
  return Object.entries(KEY_NOTES).map(([code, offset]) => {
    const white = WHITE.indexOf(offset);
    if (white >= 0) return { code, offset, black: false, left: white * w, width: w };
    const before = WHITE.filter((o) => o < offset).length; // white keys left of it
    return { code, offset, black: true, left: before * w - w * 0.3, width: w * 0.6 };
  });
});
/** Drum presets: one group of sections per pad, one pad shown at a time. */
const pads = computed(() => [...new Set((store.setup?.sections ?? []).map((x) => x.group).filter((g) => g))]);
const padChoice = ref(0);
const shownPad = computed(() => Math.min(padChoice.value, Math.max(0, pads.value.length - 1)));
watch(() => store.setup, () => (padChoice.value = 0));
const padName = (group: string) => group.replace(/ \(.*$/, "");
const sectionTitle = (sec: { group: string; title: string }) => (sec.group ? `${padName(sec.group)} · ${sec.title}` : sec.title);
/** The preset's own sections, with the shown pad's inserted after "Sound". */
const shownSections = computed(() => {
  const all = store.setup?.sections ?? [];
  const pad = pads.value[shownPad.value];
  const global = all.filter((x) => !x.group);
  const padSecs = pad ? all.filter((x) => x.group === pad) : [];
  const [sound, ...rest] = global;
  return [...(sound ? [sound] : []), ...padSecs, ...rest];
});
/** The envelope a section draws, by its title: the key prefix of its stages. */
const ENVELOPES: Record<string, string> = { "Amp envelope": "amp_env_", Filter: "filter_env_", "Modulation envelope": "mod_env_" };

/** The shape of an envelope (delay, attack, hold, decay, a fixed stretch at the sustain level,
 *  release; delay and hold only when the envelope has them) as SVG paths in a 100 × 40 box. Segment
 *  widths follow the settings' positions on their range: the device's times are not known, so it
 *  shows the shape, not a time scale. */
function envelopeShape(sec: SetupSection, prefix: string) {
  const find = (name: string) => sec.params.find((p) => p.key.endsWith(prefix + name));
  const v = (name: string) => find(name)?.num ?? 0;
  const level = Math.min(1, Math.max(0, v("sustain")));
  const MIN = 0.02; // a zero-length attack or release still shows as a steep edge
  // [width, level reached at its end]
  const stages: [number, number][] = [];
  if (find("delay")) stages.push([v("delay"), 0]);
  stages.push([Math.max(v("attack"), MIN), 1]);
  if (find("hold")) stages.push([v("hold"), 1]);
  stages.push([Math.max(v("decay"), MIN), level], [0.5, level], [Math.max(v("release"), MIN), 0]);
  const total = stages.reduce((a, [w]) => a + w, 0);
  const [top, bottom] = [3, 38];
  const y = (l: number) => bottom - l * (bottom - top);
  let x = 0;
  const pts: [number, number][] = [[0, bottom]];
  for (const [w, l] of stages) {
    x += (w / total) * 100;
    pts.push([x, y(l)]);
  }
  const line = pts.map(([px, py], i) => `${i ? "L" : "M"}${px.toFixed(2)} ${py.toFixed(2)}`).join("");
  return { line, fill: `${line}L100 ${bottom}Z`, marks: pts.slice(1, -1).map(([px]) => px) };
}

const midi = useMidiStore();
/** A key is lit while its note sounds, from the computer keyboard or the MIDI keyboard. */
function keyDown(code: string): boolean {
  if (store.isDown(code)) return true;
  const n = store.noteOf(code);
  return n !== null && midi.notes.has(n);
}

/** What a key says under its letter: its note, or its pad on a kit. */
function keyText(code: string, offset: number): string {
  if (store.isDrum) return `Pad ${offset + 1}`;
  const n = store.noteOf(code);
  return n === null ? "" : noteName(n);
}
function keyTitle(code: string, offset: number): string {
  if (store.isDrum) return `${pads.value[offset] ?? `Pad ${offset + 1}`} · key ${keyLabel(code)}`;
  return `${keyText(code, offset)} · key ${keyLabel(code)}`;
}

/** What is printed on each physical key: learnt from the keys pressed, AZERTY or QWERTY until then. */
const AZERTY: Record<string, string> = { KeyA: "Q", KeyW: "Z", KeyZ: "W", Semicolon: "M" };
const QWERTY: Record<string, string> = { Semicolon: ";" };
const azerty = navigator.language.toLowerCase().startsWith("fr");
const learnt = ref<Record<string, string>>({});
function keyLabel(code: string): string {
  return learnt.value[code] ?? (azerty ? AZERTY : QWERTY)[code] ?? code.replace(/^Key/, "");
}

/** Waveform display, as on a DJ player: "3band" draws the lows, mids and highs as three layers; "rgb"
 * draws the (min, max) envelope, each column coloured by its balance of lows (red), mids (green) and
 * highs (blue). Kept in localStorage. */
type WaveMode = "3band" | "rgb";
const WAVE_MODE_KEY = "tontools.waveMode";
const waveMode = ref<WaveMode>(
  (() => {
    try {
      return localStorage.getItem(WAVE_MODE_KEY) === "rgb" ? "rgb" : "3band";
    } catch {
      return "3band";
    }
  })(),
);
watch(waveMode, (m) => {
  try {
    localStorage.setItem(WAVE_MODE_KEY, m);
  } catch {
    // Storage unavailable: the choice holds for this session.
  }
});

/** 3Band: one SVG path per band, a vertical stroke per column centred on the middle line, lows behind,
 * highs in front. */
const BANDS = [
  { key: "low", class: "text-band-low" },
  { key: "mid", class: "text-band-mid" },
  { key: "high", class: "text-band-high" },
];
const bandPaths = computed(() =>
  BANDS.map((band, b) => ({
    ...band,
    d: (store.wave?.bands ?? []).map((col, i) => `M${i + 0.5} ${50 - Math.min(1, col[b]) * 48}V${50 + Math.min(1, col[b]) * 48 + 0.01}`).join(""),
  })),
);

/** RGB: the colour of a column comes from the sound, not from the theme. Each band is scaled by the
 * strongest one (the colour tells the balance, the height the level) and rounded to 8 steps, so columns
 * of the same colour share one path: a few dozen paths instead of one element per column. */
const rgbPaths = computed(() => {
  const w = store.wave;
  if (!w) return [];
  const byColour = new Map<string, string>();
  w.peaks.forEach(([lo, hi], i) => {
    const b = w.bands[i] ?? [0, 0, 0];
    const top = Math.max(b[0], b[1], b[2], 1e-6);
    const [r, g, bl] = b.map((v) => Math.round((v / top) * 8) * 31);
    const colour = `rgb(${r} ${g} ${bl})`;
    byColour.set(colour, (byColour.get(colour) ?? "") + `M${i + 0.5} ${50 - hi * 48}V${50 - lo * 48 + 0.01}`);
  });
  return [...byColour].map(([colour, d]) => ({ colour, d }));
});
const playheadX = computed(() => {
  const w = store.wave;
  if (!w || store.position === null || !w.frames) return null;
  return Math.min(1, (store.position * w.sample_rate) / w.frames) * WAVE_POINTS;
});

/** Mouse position over the waveform as a fraction of its width, for the "play from here" line. */
const hover = ref<number | null>(null);
const fractionOf = (e: MouseEvent) => {
  const box = (e.currentTarget as Element).getBoundingClientRect();
  return box.width ? (e.clientX - box.left) / box.width : 0;
};
const onWaveHover = (e: MouseEvent) => (hover.value = fractionOf(e));
const onWaveClick = (e: MouseEvent) => void store.seek(fractionOf(e));

function clickRow(key: string, kind: "folder" | "file") {
  if (kind === "folder") {
    store.cursor = key;
    store.toggle(key);
  } else store.pick(key);
}

// Keyboard navigation keeps the highlighted row on screen.
watch(
  () => store.cursor,
  async (key) => {
    await nextTick();
    if (key) listEl.value?.querySelector(`[data-key="${CSS.escape(key)}"]`)?.scrollIntoView({ block: "nearest" });
  },
);

function onKey(e: KeyboardEvent) {
  const target = e.target as HTMLInputElement | null;
  if (target?.type === "range") return; // the volume slider keeps its keys
  const typing = target?.tagName === "INPUT";
  const handled = () => e.preventDefault();
  // An armed preset turns the letter keys into a piano.
  if (store.armed && !typing && !e.ctrlKey && !e.metaKey && !e.altKey) {
    if (e.key.length === 1 && e.key !== " ") learnt.value = { ...learnt.value, [e.code]: e.key.toUpperCase() };
    if (e.repeat && (e.code === OCTAVE_DOWN || e.code === OCTAVE_UP)) return handled(); // held: one step only
    if (store.keyDown(e.code)) return handled();
  }
  switch (e.key) {
    case "ArrowDown":
    case "ArrowUp":
      handled();
      store.move(e.key === "ArrowDown" ? 1 : -1);
      break;
    case "ArrowRight":
      if (typing) return;
      handled();
      store.right();
      break;
    case "ArrowLeft":
      if (typing) return;
      handled();
      store.left();
      break;
    case "Enter":
      handled();
      store.activate();
      break;
    case " ":
      if (typing) return;
      handled();
      store.activate();
      break;
    case "Escape":
      store.stop();
      break;
    case "l":
    case "L":
      if (typing) return;
      handled();
      store.toggleLoop();
      break;
  }
}

function onKeyUp(e: KeyboardEvent) {
  store.keyUp(e.code);
}
// Key-ups are lost while the window has no focus: every note is released.
const onBlur = () => store.allOff();

onMounted(() => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("keyup", onKeyUp);
  window.addEventListener("blur", onBlur);
  void store.detect();
});
// Leaving the tool stops the sound.
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("keyup", onKeyUp);
  window.removeEventListener("blur", onBlur);
  store.stop();
  store.disarm();
});
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-[460px] shrink-0">
        <div class="flex gap-2.5 items-center min-w-0">
          <button v-if="card.root" class="shrink-0" :class="{ primary: store.followsCard }" :title="card.root" @click="store.setRoot(null)">
            <SdCardIcon class="icon" />{{ card.label }}
          </button>
          <button class="shrink-0" :class="{ primary: !store.followsCard }" @click="pickRoot"><FolderOpen class="icon" />Choose folder…</button>
          <span class="text-fg-dim tabular-nums truncate" v-if="!store.followsCard && store.root" :title="store.root">{{ store.root }}</span>
        </div>
        <NoCard v-if="!store.root" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <div class="relative">
            <Search class="icon absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-dim" />
            <input v-model="store.query" class="w-full pl-8" :placeholder="store.onCard ? 'Search the card by name or folder' : 'Search by name or folder'" />
          </div>
          <div class="flex flex-col gap-1.5" v-if="store.listing">
            <div class="progress">
              <div class="bar" :class="{ 'animate-pulse': store.listPercent === null }" :style="{ width: (store.listPercent ?? 100) + '%' }"></div>
            </div>
            <div class="text-fg-dim tabular-nums flex items-center gap-1.5">
              <LoaderCircle v-if="store.listPercent === null" class="icon animate-spin" />
              <template v-if="store.listProgress">
                {{ store.listProgress.phase }}<template v-if="store.listProgress.total">: {{ store.listProgress.done }} / {{ store.listProgress.total }} · {{ store.listPercent }}%</template><template v-else-if="store.listProgress.done">: {{ store.listProgress.done }} found</template>
              </template>
              <template v-else>{{ store.onCard ? "Listing the card…" : "Listing the folder…" }}</template>
            </div>
          </div>
          <div ref="listEl" class="list-box h-[68vh] flex flex-col select-none" v-else-if="store.rows.length">
            <div
              v-for="r in store.rows"
              :key="r.key"
              :data-key="r.key"
              class="flex items-center gap-1 py-px pr-1 rounded-[3px] cursor-pointer min-w-0"
              :class="store.cursor === r.key ? 'bg-accent text-on-accent' : 'hover:bg-bg-3'"
              :style="{ paddingLeft: 2 + r.depth * 14 + 'px' }"
              :title="r.key"
              @click="clickRow(r.key, r.kind)"
            >
              <template v-if="r.kind === 'folder'">
                <span class="w-4 shrink-0 inline-flex" @click.stop="store.cursor = r.key; store.toggle(r.key)">
                  <ChevronDown v-if="store.expanded.has(r.key)" class="icon" /><ChevronRight v-else class="icon" />
                </span>
                <FolderOpen v-if="store.expanded.has(r.key)" class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                <Folder v-else class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                <span class="truncate flex-1">{{ r.depth === 0 ? rootLabel(r.name) : r.name }}</span>
                <span class="tabular-nums text-[12px]" :class="store.cursor === r.key ? '' : 'text-fg-dim'">{{ r.node?.total }}</span>
              </template>
              <template v-else>
                <span class="w-4 shrink-0"></span>
                <Square v-if="store.playing && store.selected === r.key" class="icon shrink-0" />
                <template v-else-if="isPreset(r.key)">
                  <Drum v-if="store.metas.get(r.key)?.preset?.machine === 'Drum'" class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                  <KeyboardMusic v-else class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                </template>
                <FileAudio v-else class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                <span class="truncate flex-1" :class="{ 'opacity-60': store.metas.get(r.key)?.error && !store.metas.get(r.key)?.preset && store.cursor !== r.key }">{{ r.name }}</span>
                <span class="tabular-nums text-[12px]" :class="store.cursor === r.key ? '' : 'text-fg-dim'">{{ rowInfo(r.key) }}</span>
              </template>
            </div>
          </div>
          <div class="text-fg-dim" v-else-if="store.searching">No sample matches.</div>
          <div class="text-fg-dim" v-else-if="store.listedFor">{{ store.onCard ? "No audio file on the card." : "No audio file in this folder." }}</div>
          <div class="flex gap-2.5 items-center">
            <button :disabled="store.listing" @click="store.list()"><RefreshCw class="icon" />Refresh</button>
            <span class="text-fg-dim tabular-nums" v-if="store.searching">{{ store.rows.length }}<template v-if="store.rows.length >= 500">+</template> result(s)</span>
            <span class="text-fg-dim tabular-nums" v-else-if="store.listedFor">
              {{ store.files.length - store.presetCount }} samples<template v-if="store.presetCount"> · {{ store.presetCount }} presets</template>
            </span>
          </div>
          <div class="text-fg-dim text-[12px]">
            ↑ ↓ move (a sample or preset plays as soon as it is highlighted) · → open a folder · ← close it or go up · Enter / Space open, play or stop · L loop · Esc stops
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1" v-if="store.root">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

        <div class="panel flex flex-col gap-2.5" v-if="store.selected && selectedIsPreset">
          <div class="flex items-center gap-2.5 min-w-0">
            <Drum v-if="store.metas.get(store.selected)?.preset?.machine === 'Drum'" class="icon shrink-0 text-fg-dim" />
            <KeyboardMusic v-else class="icon shrink-0 text-fg-dim" />
            <div class="flex flex-col min-w-0 flex-1" :title="store.selected">
              <span class="break-all">{{ fileName(store.selected) }}</span>
              <span class="text-fg-dim text-[12px] break-all">{{ folderOf(store.selected) }}</span>
            </div>
          </div>
          <div class="flex gap-1.5 flex-wrap items-center" v-if="store.setup && (store.setup.category || store.setup.tags.length)">
            <span v-if="store.setup.category" class="mr-1.5"><span class="text-fg-dim">Category:</span> {{ store.setup.category }}</span>
            <span v-if="store.setup.tags.length" class="text-fg-dim">Tags:</span>
            <span v-for="t in store.setup.tags" :key="t" class="px-2 py-px rounded-full text-[11px] border border-line text-fg-dim">{{ t }}</span>
          </div>
          <div class="msg msg-warn">
            Only the preset's samples are played, without effects or sound settings (tune, filter, envelopes, LFOs,
            arpeggiator): the Tonverk will sound different.
          </div>
          <div class="msg msg-err" v-if="store.auditionError">{{ store.auditionError }}</div>
          <template v-else>
            <!-- Shown at once, played once the samples are loaded: the panel does not jump. -->
            <div class="relative h-28 select-none touch-none" aria-label="Keyboard" :aria-busy="store.arming">
              <div v-if="!store.armed" class="absolute inset-0 z-20 flex items-center justify-center gap-2 text-fg">
                <span class="inline-flex items-center gap-2 bg-bg-2 border border-line rounded px-2.5 py-1"><LoaderCircle class="icon animate-spin" />Loading the samples…</span>
              </div>
              <div
                v-for="k in pianoKeys"
                :key="k.code"
                class="absolute rounded-b flex flex-col justify-end items-center pb-1 text-[11px] border"
                :class="[
                  store.armed ? 'cursor-pointer' : 'opacity-40 pointer-events-none',
                  k.black ? 'h-[62%] z-10 border-bg' : 'h-full border-line',
                  keyDown(k.code) ? 'bg-accent text-on-accent' : k.black ? 'bg-fg text-bg' : 'bg-bg-3 text-fg',
                ]"
                :style="{ left: k.left + '%', width: k.width + '%' }"
                :title="keyTitle(k.code, k.offset)"
                @pointerdown.prevent="store.keyDown(k.code)"
                @pointerup="store.keyUp(k.code)"
                @pointerleave="store.keyUp(k.code)"
              >
                <span class="font-semibold">{{ keyLabel(k.code) }}</span>
                <span v-if="!k.black" class="opacity-70">{{ keyText(k.code, k.offset) }}</span>
              </div>
            </div>
            <div class="text-fg-dim text-[12px]" v-if="store.isDrum">
              Keys {{ keyLabel(DRUM_KEYS[0]) }} to {{ keyLabel(DRUM_KEYS[DRUM_KEYS.length - 1]) }} play pads 1 to 8 · velocity {{ LIVE_VELOCITY }}
            </div>
            <div class="flex items-center gap-2.5 flex-wrap" v-else>
              <button :disabled="!store.armed" @click="store.keyDown(OCTAVE_DOWN)"><Minus class="icon" />Octave</button>
              <span class="tabular-nums">{{ keyLabel("KeyA") }} = {{ noteName(store.keyNote(0)) }}</span>
              <button :disabled="!store.armed" @click="store.keyDown(OCTAVE_UP)"><Plus class="icon" />Octave</button>
              <span class="text-fg-dim text-[12px]">octave keys {{ keyLabel(OCTAVE_DOWN) }} / {{ keyLabel(OCTAVE_UP) }} · velocity {{ LIVE_VELOCITY }}</span>
            </div>
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums" v-if="store.armed">
              <span class="text-fg-dim">Machine</span><span>{{ store.armed.machine }}</span>
              <span class="text-fg-dim">Multi-sample</span>
              <span>
                {{ store.armed.key_zones }} key zone(s), {{ noteName(store.armed.low) }} – {{ noteName(store.armed.high) }}<template v-if="store.metas.get(store.selected)?.preset"> · {{ store.metas.get(store.selected)?.preset?.samples }} sample file(s)</template>
              </span>
              <template v-if="selectedFile"><span class="text-fg-dim">Size</span><span>{{ formatBytes(selectedFile.size) }}</span></template>
            </div>
            <div class="msg msg-err" v-if="store.armed?.missing.length">
              {{ store.armed.missing.length }} sample file(s) not found, their notes are silent:
              <div v-for="m in store.armed.missing" :key="m" class="break-all text-[12px]">{{ m }}</div>
            </div>
            <div class="text-fg-dim text-[12px]">
              Play it with the computer keyboard, laid out like a piano as in Ableton Live, or click the keys<template v-if="midi.current">, or
              with {{ shortName(midi.current) }}</template><template v-else>; a MIDI keyboard can be picked in the top bar</template>.
            </div>
          </template>
          <div class="msg msg-err" v-if="store.setupError">{{ store.setupError }}</div>
          <template v-if="store.setup">
            <h3 class="mt-1">Setup</h3>
            <div class="flex gap-1.5 flex-wrap" v-if="pads.length" role="group" aria-label="Pads">
              <button v-for="(g, i) in pads" :key="g" class="text-[12px] px-2" :class="{ primary: shownPad === i }" :title="g" @click="padChoice = i">
                {{ padName(g) }}
              </button>
            </div>
            <div class="grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-2 items-start">
              <template v-for="sec in shownSections" :key="sec.group + sec.title">
                <div v-if="sec.active" class="bg-bg-3 rounded p-2 flex flex-col gap-1">
                  <div class="font-semibold">{{ sectionTitle(sec) }}</div>
                  <svg
                    v-if="ENVELOPES[sec.title]"
                    class="w-full h-16 text-accent"
                    viewBox="0 0 100 40"
                    preserveAspectRatio="none"
                    role="img"
                    :aria-label="`${sec.title} shape`"
                  >
                    <title>Shape of the envelope: its stages and sustain level (widths follow the settings, not a time scale)</title>
                    <line v-for="(m, i) in envelopeShape(sec, ENVELOPES[sec.title]).marks" :key="i" :x1="m" :x2="m" y1="2" y2="38" class="text-line" stroke="currentColor" stroke-width="1" stroke-dasharray="2 2" vector-effect="non-scaling-stroke" />
                    <path :d="envelopeShape(sec, ENVELOPES[sec.title]).fill" fill="currentColor" fill-opacity="0.18" />
                    <path :d="envelopeShape(sec, ENVELOPES[sec.title]).line" fill="none" stroke="currentColor" stroke-width="1.5" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
                  </svg>
                  <div class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-px text-[12px] tabular-nums">
                    <template v-for="pr in sec.params" :key="pr.key + pr.label">
                      <span class="text-fg-dim" :title="pr.key">{{ pr.label }}</span><span class="break-all">{{ pr.value }}</span>
                    </template>
                  </div>
                </div>
                <details v-else class="bg-bg-3 rounded p-2 opacity-60">
                  <summary class="cursor-pointer">{{ sectionTitle(sec) }} <span class="text-fg-dim">· off</span></summary>
                  <div class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-px text-[12px] tabular-nums mt-1">
                    <template v-for="pr in sec.params" :key="pr.key + pr.label">
                      <span class="text-fg-dim" :title="pr.key">{{ pr.label }}</span><span class="break-all">{{ pr.value }}</span>
                    </template>
                    <span v-if="!sec.params.length" class="text-fg-dim col-span-2">nothing set</span>
                  </div>
                </details>
              </template>
            </div>
            <div class="text-fg-dim text-[12px]">
              Values are the position of each setting on its range (0 to 100 %, or from −100 to +100 % around the centre for
              depth, pan, tune, fade and spread): the Tonverk shows them on its own scale (ms, Hz, dB…), which is not
              documented. Numbers marked # are choices from a list whose meaning is not documented either.
            </div>
            <details class="text-[12px]">
              <summary class="cursor-pointer text-fg-dim">All parameters ({{ store.setup.groups.reduce((n, g) => n + g.params.length, 0) }}), as written in the file</summary>
              <div class="flex flex-col gap-2 mt-2">
                <div v-for="g in store.setup.groups" :key="g.title">
                  <div class="font-semibold">{{ g.title }}</div>
                  <div class="grid grid-cols-[auto_1fr] gap-x-3 font-mono">
                    <template v-for="pr in g.params" :key="pr.key">
                      <span class="text-fg-dim">{{ pr.key }}</span><span class="break-all">{{ pr.value === "" ? "''" : pr.value }}</span>
                    </template>
                  </div>
                </div>
              </div>
            </details>
          </template>
        </div>

        <div class="panel flex flex-col gap-2" v-if="store.selected && !selectedIsPreset">
          <div class="flex items-center gap-2.5 min-w-0">
            <button class="shrink-0" @click="store.playing ? store.stop() : store.play(store.selected!)">
              <Square v-if="store.playing" class="icon" /><Play v-else class="icon" />{{ store.playing ? "Stop" : "Play" }}
            </button>
            <button class="shrink-0" :class="{ primary: store.looped }" :aria-pressed="store.looped" :title="loopTitle" @click="store.toggleLoop()">
              <Repeat class="icon" />Loop<span v-if="store.loopOverride === null" class="text-[10px] uppercase tracking-[.06em] opacity-75">auto</span>
            </button>
            <div class="flex flex-col min-w-0 flex-1" :title="store.selected">
              <span class="break-all">{{ fileName(store.selected) }}</span>
              <span class="text-fg-dim text-[12px] break-all">{{ folderOf(store.selected) }}</span>
            </div>
            <div class="flex shrink-0" role="group" aria-label="Waveform colours">
              <button
                v-for="m in (['3band', 'rgb'] as const)"
                :key="m"
                class="text-[12px] px-2 first:rounded-r-none last:rounded-l-none last:-ml-px"
                :class="{ primary: waveMode === m }"
                :aria-pressed="waveMode === m"
                :title="m === '3band' ? 'Lows, mids and highs as three layers' : 'Colour by balance: lows red, mids green, highs blue'"
                @click="waveMode = m"
              >
                {{ m === "3band" ? "3Band" : "RGB" }}
              </button>
            </div>
          </div>
          <div class="h-32 rounded relative flex items-center justify-center" :class="waveMode === 'rgb' ? 'bg-wave-bg' : 'bg-bg-3'">
            <LoaderCircle v-if="store.loadingWave" class="icon animate-spin text-fg-dim" />
            <svg
              v-else-if="store.wave"
              class="w-full h-full cursor-pointer"
              :viewBox="`0 0 ${WAVE_POINTS} 100`"
              preserveAspectRatio="none"
              @click="onWaveClick"
              @mousemove="onWaveHover"
              @mouseleave="hover = null"
            >
              <template v-if="waveMode === '3band'">
                <path v-for="band in bandPaths" :key="band.key" :d="band.d" :class="band.class" stroke="currentColor" stroke-width="1" fill="none" vector-effect="non-scaling-stroke" />
              </template>
              <template v-else>
                <path v-for="p in rgbPaths" :key="p.colour" :d="p.d" :stroke="p.colour" stroke-width="1" fill="none" vector-effect="non-scaling-stroke" />
              </template>
              <line v-if="hover !== null" :x1="hover * WAVE_POINTS" :x2="hover * WAVE_POINTS" y1="0" y2="100" class="text-fg-dim" stroke="currentColor" stroke-width="1" stroke-dasharray="3 3" vector-effect="non-scaling-stroke" />
              <line v-if="playheadX !== null" :x1="playheadX" :x2="playheadX" y1="0" y2="100" class="text-fg" stroke="currentColor" stroke-width="1.5" vector-effect="non-scaling-stroke" />
            </svg>
            <span v-else-if="store.auditionError" class="text-bad px-3 text-center">{{ store.auditionError }}</span>
            <span v-if="store.wave && !store.wave.complete" class="absolute top-1 right-2 text-[11px] text-fg-dim">Reading…</span>
          </div>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
            <template v-if="selectedMeta">
              <span class="text-fg-dim">Length</span><span>{{ lengthText(seconds(store.selected)) }}</span>
              <span class="text-fg-dim">Format</span>
              <span>
                {{ selectedMeta.sample_rate / 1000 }} kHz · {{ selectedMeta.channels === 1 ? "mono" : selectedMeta.channels === 2 ? "stereo" : `${selectedMeta.channels} ch` }}<template v-if="selectedMeta.bits_per_sample"> · {{ selectedMeta.bits_per_sample }}-bit</template>
                <span class="text-warn" v-if="selectedMeta.sample_rate !== 48000"> · not 48 kHz</span>
              </span>
            </template>
            <template v-if="selectedFile"><span class="text-fg-dim">Size</span><span>{{ formatBytes(selectedFile.size) }}</span></template>
            <span class="text-fg-dim">Loop</span>
            <span>
              <template v-if="store.loopOverride !== null">
                forced {{ store.loopOverride ? "on" : "off" }} ·
                <a href="#" class="text-accent no-underline hover:underline" @click.prevent="store.autoLoop()">back to auto</a>
              </template>
              <template v-else-if="store.loopHint">
                {{ store.loopHint.looped ? "on" : "off" }}: {{ store.loopHint.reason }}<span class="text-fg-dim" v-if="store.loopHint.source === 'name'"> (a guess)</span>
              </template>
              <template v-else-if="store.wave">off: no clue in the file or its name</template>
            </span>
            <template v-if="store.onCard">
              <span class="text-fg-dim">Used</span>
              <span>
                <template v-if="store.isUsed(store.selected) === true">by a project, a .elmulti or a preset</template>
                <template v-else-if="store.isUsed(store.selected) === false">not by any project, .elmulti or preset</template>
                <template v-else><span class="text-fg-dim">reading the projects…</span></template>
              </span>
            </template>
          </div>
        </div>

        <div class="panel flex flex-col gap-2" v-if="store.cursorFolder">
          <h3 class="break-all">{{ store.cursorFolder.parent ? store.cursorFolder.name : rootLabel(store.cursorFolder.name) }}</h3>
          <div class="text-fg-dim text-[12px] break-all" v-if="store.cursorFolder.parent">{{ store.cursorFolder.rel }}</div>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
            <span class="text-fg-dim">Files</span><span>{{ store.cursorFolder.total }}</span>
            <span class="text-fg-dim">Size</span><span>{{ formatBytes(store.cursorFolder.bytes) }}</span>
          </div>
        </div>

        <div class="text-fg-dim" v-if="!store.selected && !store.cursorFolder && store.listedFor">Pick a sample or a preset on the left to listen to it.</div>
      </div>
    </div>
  </div>
</template>
