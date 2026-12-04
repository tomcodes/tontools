<script setup lang="ts">
import { computed, ref } from "vue";
import { formatDuration } from "../format";

/** One note of the render drawn as an envelope: the pre-roll before the first note, the note held (note length),
 * its release, the guard, then the next note starting. Widths follow the durations, with a minimum so a short one
 * keeps its name and value readable. Dragging a vertical edge sets the duration before it, at the seconds-per-pixel
 * of the moment the drag started. */
const props = defineProps<{ preRoll: number; noteLen: number; release: number; guard: number; count?: number }>();
const emit = defineEmits<{
  "update:preRoll": [value: number];
  "update:noteLen": [value: number];
  "update:release": [value: number];
  "update:guard": [value: number];
}>();

const VW = 328;
const VH = 118;
const LEFT = 2;
const RIGHT = 2;
const TOP = 14;
const BASE = 72; // the silence line
const plotW = VW - LEFT - RIGHT;

const num = (v: number) => (Number.isFinite(v) ? Math.max(0, v) : 0);
const slot = computed(() => num(props.noteLen) + num(props.release) + num(props.guard));
const STUB = 26; // the next note
const MIN = 40; // narrowest segment

/** Segment widths in pixels: proportional to the durations, none under MIN. */
const widths = computed(() => {
  const vals = [num(props.preRoll), num(props.noteLen), num(props.release), num(props.guard)];
  const avail = plotW - STUB;
  const w = vals.map(() => 0);
  let fixed = new Set<number>();
  for (let pass = 0; pass < 4; pass++) {
    const rest = avail - fixed.size * MIN;
    const sum = vals.reduce((a, v, i) => (fixed.has(i) ? a : a + v), 0);
    let changed = false;
    vals.forEach((v, i) => {
      if (fixed.has(i)) return;
      w[i] = sum > 0 ? (v / sum) * rest : rest / (vals.length - fixed.size);
      if (w[i] < MIN) {
        fixed = new Set(fixed).add(i);
        changed = true;
      }
    });
    fixed.forEach((i) => (w[i] = MIN));
    if (!changed) break;
  }
  return w;
});
/** x of each edge: start, end of pre-roll, of note, of release, of guard. */
const xs = computed(() => {
  const out = [LEFT];
  for (const w of widths.value) out.push(out[out.length - 1] + w);
  return out;
});

/** The envelope: a short attack, held, then an exponential-looking release down to silence; the next note's start. */
const envelope = computed(() => {
  const [, a, b, c] = xs.value;
  const pts: string[] = [`${a},${BASE}`, `${a + 2},${TOP}`, `${b},${TOP}`];
  for (let k = 1; k <= 24; k++) {
    const t = k / 24;
    const level = Math.pow(1 - t, 3);
    pts.push(`${(b + (c - b) * t).toFixed(1)},${(BASE - (BASE - TOP) * level).toFixed(1)}`);
  }
  return pts.join(" ");
});
const releaseEnd = computed(() => xs.value[3]);
const next = computed(() => {
  const d = xs.value[4];
  return `${d},${BASE} ${d + 2},${TOP} ${VW - RIGHT},${TOP}`;
});

const SEGMENTS = [
  { key: "preRoll", name: "pre-roll" },
  { key: "noteLen", name: "note" },
  { key: "release", name: "release" },
  { key: "guard", name: "guard" },
] as const;
type Key = (typeof SEGMENTS)[number]["key"];

const segs = computed(() => SEGMENTS.map((s, i) => ({ ...s, from: xs.value[i], to: xs.value[i + 1], value: num(props[s.key]) })));
const secs = (v: number) => `${Math.round(v * 10) / 10} s`;

const summary = computed(() => {
  const s = `${secs(slot.value)} per note`;
  if (!props.count) return s;
  const total = num(props.preRoll) + props.count * slot.value + num(props.noteLen) + num(props.release);
  return `${s} × ${props.count} = ${formatDuration(total)}`;
});

// Dragging an edge: the one under the pointer, within a few pixels.
const svg = ref<SVGSVGElement | null>(null);
const dragging = ref<Key | null>(null);
const near = ref<Key | null>(null);

function px(e: PointerEvent) {
  const r = svg.value!.getBoundingClientRect();
  return ((e.clientX - r.left) / r.width) * VW;
}
function edgeAt(p: number): Key | null {
  let best: Key | null = null;
  let dist = 8;
  for (const s of [...segs.value].reverse()) {
    const dd = Math.abs(s.to - p);
    const k = s.key;
    if (dd < dist) {
      best = k;
      dist = dd;
    }
  }
  return best;
}
/** While dragging: where the segment starts and its seconds per pixel, both taken when the drag started. */
let grab = { from: 0, rate: 0.05 };
function apply(e: PointerEvent) {
  const k = dragging.value;
  if (!k) return;
  const min = k === "noteLen" ? 0.1 : 0;
  const v = Math.max(min, Math.round((px(e) - grab.from) * grab.rate * 10) / 10);
  if (v !== num(props[k])) emit(`update:${k}` as "update:noteLen", v);
}
function down(e: PointerEvent) {
  const k = edgeAt(px(e));
  if (!k || !svg.value) return;
  dragging.value = k;
  const seg = segs.value.find((s) => s.key === k)!;
  // The segment's own seconds per pixel, so the edge starts where it is drawn; an empty segment takes the
  // drawing's true scale.
  const w = seg.to - seg.from;
  const rate = seg.value > 0 && w > 0 ? seg.value / w : (num(props.preRoll) + slot.value) / (plotW - STUB);
  grab = { from: seg.from, rate: Math.max(0.005, rate) };
  try {
    svg.value.setPointerCapture(e.pointerId);
  } catch {
    // no active pointer (a synthetic event)
  }
}
function move(e: PointerEvent) {
  if (dragging.value) apply(e);
  else near.value = edgeAt(px(e));
}
function up() {
  dragging.value = null;
}
</script>

<template>
  <div class="flex flex-col gap-1">
    <div class="text-fg-dim text-[12px] h-4 truncate tabular-nums">{{ summary }}</div>
    <svg
      ref="svg"
      :viewBox="`0 0 ${VW} ${VH}`"
      class="w-full h-auto select-none touch-none"
      :class="dragging || near ? 'cursor-ew-resize' : ''"
      @pointerdown="down"
      @pointermove="move"
      @pointerup="up"
      @pointercancel="up"
      @pointerleave="near = null"
    >
      <line :x1="LEFT" :x2="VW - RIGHT" :y1="BASE" :y2="BASE" style="stroke: var(--line); stroke-width: 1" />
      <!-- This note and the next one -->
      <polygon :points="`${envelope} ${releaseEnd},${BASE}`" style="fill: var(--accent); opacity: 0.22" />
      <polyline :points="envelope" style="fill: none; stroke: var(--accent); stroke-width: 1.5" />
      <polyline :points="next" style="fill: none; stroke: var(--accent); stroke-width: 1.5; stroke-dasharray: 3 3; opacity: 0.6" />
      <!-- Edges: dragged to set the duration before them -->
      <g v-for="s in segs" :key="s.key">
        <line
          :x1="s.to"
          :x2="s.to"
          :y1="TOP - 8"
          :y2="BASE + 4"
          :style="{ stroke: dragging === s.key || near === s.key ? 'var(--accent)' : 'var(--fg-dim)', strokeWidth: dragging === s.key || near === s.key ? 2 : 1, opacity: dragging === s.key || near === s.key ? 1 : 0.5 }"
        />
      </g>
      <!-- Names and durations, under each segment wide enough to hold them -->
      <g v-for="s in segs" :key="`l${s.key}`">
        <text :x="(s.from + s.to) / 2" :y="BASE + 18" text-anchor="middle" style="fill: var(--fg-dim); font-size: 10px">{{ s.name }}</text>
        <text :x="(s.from + s.to) / 2" :y="BASE + 31" text-anchor="middle" class="tabular-nums" style="fill: var(--fg); font-size: 11px">{{ secs(s.value) }}</text>
      </g>
      <text :x="VW - RIGHT - 2" :y="TOP - 4" text-anchor="end" style="fill: var(--fg-dim); font-size: 10px">next note</text>
    </svg>
    <div class="text-fg-dim text-[12px]">Drag an edge to change the duration before it.</div>
  </div>
</template>
