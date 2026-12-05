<script setup lang="ts">
/** An amplitude envelope drawn as on the Tonverk's AMP page (delay, attack, hold, decay, sustain, release)
 *  and changed by dragging its points, or typed under it. Each stage gets a share of the width and its time
 *  follows a cube-root scale inside it, so short times stay easy to set; the sustain is a fixed stretch. */
import { RotateCcw } from "lucide-vue-next";
import { computed, ref } from "vue";
import type { Envelope } from "../types";

const env = defineModel<Envelope>({ required: true });

type Stage = "delay" | "attack" | "hold" | "decay" | "release";
/** Longest time per stage (s) and share of the width (%). */
const MAX: Record<Stage, number> = { delay: 2, attack: 10, hold: 10, decay: 10, release: 20 };
const SHARE: Record<Stage, number> = { delay: 12, attack: 20, hold: 12, decay: 20, release: 24 };
const SUSTAIN_SHARE = 12;
const DEFAULT: Envelope = { delay: 0, attack: 0.005, hold: 0, decay: 0, sustain: 1, release: 0.4 };

const width = (s: Stage) => SHARE[s] * Math.cbrt(Math.min(1, Math.max(0, env.value[s] / MAX[s])));
/** The shape is stretched to fill the box (at most ×3), the stretch frozen while a point is dragged so
 *  the points do not run away from the pointer. */
const rawTotal = () => width("delay") + width("attack") + width("hold") + width("decay") + SUSTAIN_SHARE + width("release");
const frozen = ref<number | null>(null);
const stretch = computed(() => frozen.value ?? Math.min(3, 96 / rawTotal()));
/** x (%) at the end of each stage. */
const xs = computed(() => {
  const k = stretch.value;
  const d = width("delay") * k;
  const a = d + width("attack") * k;
  const h = a + width("hold") * k;
  const dc = h + width("decay") * k;
  const s = dc + SUSTAIN_SHARE * k;
  return { delay: d, attack: a, hold: h, decay: dc, sustain: s, release: s + width("release") * k };
});
const TOP = 8;
const BOTTOM = 92;
const y = (level: number) => BOTTOM - level * (BOTTOM - TOP);
const shape = computed(() => {
  const x = xs.value;
  const s = env.value.sustain;
  const pts: [number, number][] = [
    [0, y(0)],
    [x.delay, y(0)],
    [x.attack, y(1)],
    [x.hold, y(1)],
    [x.decay, y(s)],
    [x.sustain, y(s)],
    [x.release, y(0)],
  ];
  const line = pts.map(([px, py], i) => `${i ? "L" : "M"}${px.toFixed(2)} ${py.toFixed(2)}`).join("");
  return { line, fill: `${line}Z` };
});

/** The draggable points: the stage whose time they set (its start = the previous point), and the sustain. */
const handles = computed(() => {
  const x = xs.value;
  const s = env.value.sustain;
  return [
    { key: "delay", x: x.delay, y: y(0), stage: "delay" as Stage, from: 0, level: false },
    { key: "attack", x: x.attack, y: y(1), stage: "attack" as Stage, from: x.delay, level: false },
    { key: "hold", x: x.hold, y: y(1), stage: "hold" as Stage, from: x.attack, level: false },
    { key: "decay", x: x.decay, y: y(s), stage: "decay" as Stage, from: x.hold, level: true },
    { key: "sustain", x: x.sustain, y: y(s), stage: null, from: 0, level: true },
    { key: "release", x: x.release, y: y(0), stage: "release" as Stage, from: x.sustain, level: false },
  ];
});

const box = ref<HTMLElement | null>(null);
let drag: { stage: Stage | null; from: number; level: boolean } | null = null;
function grab(h: (typeof handles.value)[number], e: PointerEvent) {
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  drag = { stage: h.stage, from: h.from, level: h.level };
  frozen.value = stretch.value;
}
function move(e: PointerEvent) {
  if (!drag || !box.value) return;
  const r = box.value.getBoundingClientRect();
  const px = ((e.clientX - r.left) / r.width) * 100;
  const py = ((e.clientY - r.top) / r.height) * 100;
  const next = { ...env.value };
  if (drag.stage) {
    const f = Math.min(1, Math.max(0, (px - drag.from) / (SHARE[drag.stage] * stretch.value)));
    next[drag.stage] = round(MAX[drag.stage] * f ** 3);
  }
  if (drag.level) next.sustain = Math.round(Math.min(1, Math.max(0, (BOTTOM - py) / (BOTTOM - TOP))) * 100) / 100;
  env.value = next;
}
function drop() {
  drag = null;
  frozen.value = null;
}
/** Times kept to the millisecond. */
const round = (s: number) => Math.round(s * 1000) / 1000;

const fmt = (s: number) => (s < 1 ? `${Math.round(s * 1000)}ms` : `${s.toFixed(2)}s`);
const FIELDS: { key: keyof Envelope; label: string }[] = [
  { key: "delay", label: "DLY" },
  { key: "attack", label: "ATK" },
  { key: "hold", label: "HLD" },
  { key: "decay", label: "DEC" },
  { key: "sustain", label: "SUS" },
  { key: "release", label: "REL" },
];
const shown = (k: keyof Envelope) => (k === "sustain" ? `${Math.round(env.value.sustain * 100)}%` : fmt(env.value[k]));
/** A typed value: seconds for a time (ms with "ms"), percent for the sustain. */
function typed(k: keyof Envelope, raw: string) {
  const n = parseFloat(raw.replace(",", "."));
  if (Number.isNaN(n)) return;
  const next = { ...env.value };
  if (k === "sustain") next.sustain = Math.min(1, Math.max(0, n / 100));
  else next[k] = Math.min(MAX[k as Stage], Math.max(0, round(/ms/.test(raw) || n > 50 ? n / 1000 : n)));
  env.value = next;
}
</script>

<template>
  <div class="flex flex-col gap-2">
    <div ref="box" class="relative h-28 rounded bg-bg-3 select-none touch-none" @pointermove="move" @pointerup="drop" @pointercancel="drop">
      <svg class="absolute inset-0 w-full h-full" viewBox="0 0 100 100" preserveAspectRatio="none">
        <path :d="shape.fill" class="fill-accent/20" />
        <path :d="shape.line" class="stroke-accent fill-none" stroke-width="2" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
      </svg>
      <div
        v-for="h in handles"
        :key="h.key"
        class="absolute w-3 h-3 -ml-1.5 -mt-1.5 rounded-full bg-accent border-2 border-bg-2 z-10"
        :class="h.stage && h.level ? 'cursor-move' : h.level ? 'cursor-ns-resize' : 'cursor-ew-resize'"
        :style="{ left: h.x + '%', top: h.y + '%' }"
        :title="h.key === 'sustain' ? 'Sustain level' : h.level ? 'Decay time and sustain level' : `${h.key[0].toUpperCase()}${h.key.slice(1)} time`"
        @pointerdown.prevent="grab(h, $event)"
      ></div>
    </div>
    <div class="grid grid-cols-6 gap-1 text-center">
      <label v-for="f in FIELDS" :key="f.key" class="flex flex-col gap-0.5 text-[11px] text-fg-dim">
        {{ f.label }}
        <input type="text" class="w-full px-0 py-0.5 text-[11px] text-center tabular-nums" :value="shown(f.key)" @change="typed(f.key, ($event.target as HTMLInputElement).value)" />
      </label>
    </div>
    <div class="flex items-center gap-2">
      <button class="px-2 py-0.5 text-[12px]" @click="env = { ...DEFAULT }"><RotateCcw class="icon" />Reset</button>
      <span class="text-fg-dim text-[12px]">Drag the points, or type a time (s or ms) or the sustain (%).</span>
    </div>
  </div>
</template>
