<script setup lang="ts">
import { computed, ref } from "vue";

/** The velocity layers, as Ableton Live's Velocity device draws its curve. Across: the layers, first to last.
 * Up: velocity. For each layer, the velocity the DAW records it at (dot), on the curve set by min, max and drive,
 * and the band of velocities played on the Tonverk that pick it (bar: from its threshold up to the next one's,
 * thresholds halfway between two recorded velocities, as Slice writes them). Drag the first dot for the min, the
 * last one for the max, anywhere else to bend the curve (drive); double-click puts the drive back to 0. The
 * velocities are computed here as `plan.rs` does, so the chart follows the pointer at once. */
const props = defineProps<{ layers: number; min: number; max: number; drive: number }>();
const emit = defineEmits<{ "update:min": [value: number]; "update:max": [value: number]; "update:drive": [value: number] }>();

// Sized for the Velocity Layers panel (about 330 px wide): one viewBox unit ≈ one pixel.
const VW = 328;
const VH = 150;
const LEFT = 38;
const RIGHT = 6;
const TOP = 6;
const BOTTOM = 30;
const plotW = VW - LEFT - RIGHT;
const plotH = VH - TOP - BOTTOM;

const exponent = computed(() => Math.pow(2, -Math.max(-100, Math.min(100, props.drive)) / 50));
const shape = (t: number) => props.min + (props.max - props.min) * Math.pow(t, exponent.value);

/** As `PlanParams::velocities`: evenly spaced positions along the curve, rounded, repeats dropped. */
const velocities = computed(() => {
  const n = Math.max(1, Math.min(32, Math.round(props.layers) || 1));
  const out: number[] = [];
  for (let k = 0; k < n; k++) {
    const t = n === 1 ? 1 : k / (n - 1);
    const v = Math.min(127, Math.max(1, Math.round(shape(t))));
    if (out[out.length - 1] !== v) out.push(v);
  }
  return out;
});

const y = (v: number) => TOP + plotH * (1 - v / 127);
const colW = computed(() => plotW / Math.max(1, velocities.value.length));
const cx = (i: number) => LEFT + colW.value * (i + 0.5);
/** x of a position t in 0..1 along the layers (first dot to last dot). */
const tx = (t: number) => cx(0) + (cx(velocities.value.length - 1) - cx(0)) * t;

/** Velocities 1..127 played on the device that pick each layer. A layer whose band is empty never plays. */
const bands = computed(() => {
  const v = velocities.value;
  const thr = v.map((cur, i) => (i === 0 ? 0 : (v[i - 1] + cur) / 2));
  return v.map((_, i) => {
    const from = Math.max(1, Math.ceil(thr[i]));
    const to = i + 1 < v.length ? Math.ceil(thr[i + 1]) - 1 : 127;
    return { from, to };
  });
});

/** The continuous curve the layers are taken from. */
const line = computed(() => {
  if (velocities.value.length < 2) return "";
  const pts: string[] = [];
  for (let k = 0; k <= 48; k++) {
    const t = k / 48;
    pts.push(`${tx(t).toFixed(1)},${y(shape(t)).toFixed(1)}`);
  }
  return pts.join(" ");
});
const labelEvery = computed(() => Math.ceil(velocities.value.length / 8));

// Dragging.
const svg = ref<SVGSVGElement | null>(null);
const dragging = ref<"min" | "max" | "drive" | null>(null);
const hovered = ref<number | null>(null);

const info = computed(() => {
  if (dragging.value === "drive") return `Drive ${Math.round(props.drive)}`;
  if (dragging.value === "min") return `Min ${props.min}`;
  if (dragging.value === "max") return `Max ${props.max}`;
  const i = hovered.value;
  if (i === null || i >= velocities.value.length) return null;
  const b = bands.value[i];
  const range = b.from > b.to ? "never played" : b.from === b.to ? `played at ${b.from}` : `played at ${b.from}–${b.to}`;
  return `Layer ${i + 1}: recorded at ${velocities.value[i]}, ${range}`;
});
const summary = computed(() => {
  const v = velocities.value;
  const s = `${v.length} layer${v.length > 1 ? "s" : ""}, recorded at ${v[0]} to ${v[v.length - 1]}`;
  return v.length < Math.round(props.layers) ? `${s} (repeats merged)` : s;
});

function point(e: PointerEvent) {
  const r = svg.value!.getBoundingClientRect();
  return { x: ((e.clientX - r.left) / r.width) * VW, y: ((e.clientY - r.top) / r.height) * VH };
}
const velAt = (py: number) => Math.round(Math.min(127, Math.max(1, (1 - (py - TOP) / plotH) * 127)));

function apply(e: PointerEvent) {
  const p = point(e);
  if (dragging.value === "min") emit("update:min", Math.min(props.max, velAt(p.y)));
  else if (dragging.value === "max") emit("update:max", Math.max(props.min, velAt(p.y)));
  else if (dragging.value === "drive") {
    // The curve is bent to pass through the pointer: (v - min) / (max - min) = t^e, e = 2^(-drive / 50).
    const span = cx(velocities.value.length - 1) - cx(0);
    const t = Math.min(0.95, Math.max(0.05, (p.x - cx(0)) / span));
    const f = Math.min(0.99, Math.max(0.01, (velAt(p.y) - props.min) / Math.max(1, props.max - props.min)));
    const e2 = Math.log(f) / Math.log(t);
    emit("update:drive", Math.round(Math.max(-100, Math.min(100, -50 * Math.log2(e2)))));
  }
}

function down(e: PointerEvent) {
  if (!svg.value) return;
  const n = velocities.value.length;
  const col = Math.floor((point(e).x - LEFT) / colW.value);
  if (n === 1 || col >= n - 1) dragging.value = "max";
  else if (col <= 0) dragging.value = "min";
  else if (props.max > props.min) dragging.value = "drive";
  else return;
  try {
    svg.value.setPointerCapture(e.pointerId);
  } catch {
    // no active pointer (a synthetic event)
  }
  apply(e);
}
function move(e: PointerEvent) {
  if (dragging.value) apply(e);
  else {
    const col = Math.floor((point(e).x - LEFT) / colW.value);
    hovered.value = col >= 0 && col < velocities.value.length ? col : null;
  }
}
function up() {
  dragging.value = null;
}
</script>

<template>
  <div class="flex flex-col gap-1">
    <div class="text-fg-dim text-[12px] h-4 truncate tabular-nums">{{ info ?? summary }}</div>
    <svg
      ref="svg"
      :viewBox="`0 0 ${VW} ${VH}`"
      class="w-full h-auto select-none touch-none cursor-ns-resize"
      @pointerdown="down"
      @pointermove="move"
      @pointerup="up"
      @pointercancel="up"
      @pointerleave="hovered = null"
      @dblclick="emit('update:drive', 0)"
    >
      <!-- Axes -->
      <text :x="9" :y="TOP + plotH / 2" text-anchor="middle" :transform="`rotate(-90 9 ${TOP + plotH / 2})`" style="fill: var(--fg-dim); font-size: 10px">velocity 1–127</text>
      <text :x="LEFT + plotW / 2" :y="VH - 2" text-anchor="middle" style="fill: var(--fg-dim); font-size: 10px">velocity layers, softest → loudest</text>
      <g v-for="g in [1, 64, 127]" :key="g">
        <line :x1="LEFT" :x2="VW - RIGHT" :y1="y(g)" :y2="y(g)" style="stroke: var(--line); stroke-width: 1" />
        <text :x="LEFT - 4" :y="y(g) + 3" text-anchor="end" style="fill: var(--fg-dim); font-size: 10px">{{ g }}</text>
      </g>
      <!-- Bands: the velocities played on the Tonverk that pick each layer -->
      <g v-for="(b, i) in bands" :key="i">
        <rect
          v-if="b.from <= b.to"
          :x="cx(i) - colW * 0.35"
          :width="colW * 0.7"
          :y="y(b.to + 0.5)"
          :height="y(b.from - 0.5) - y(b.to + 0.5)"
          rx="2"
          :style="{ fill: 'var(--accent)', opacity: hovered === i ? 0.45 : 0.22 }"
        />
        <text
          v-if="i % labelEvery === 0 || (i === velocities.length - 1 && i % labelEvery > labelEvery / 2)"
          :x="cx(i)"
          :y="TOP + plotH + 11"
          text-anchor="middle"
          style="fill: var(--fg-dim); font-size: 10px"
        >{{ i + 1 }}</text>
      </g>
      <!-- The curve and the velocities the DAW records -->
      <polyline v-if="line" :points="line" style="fill: none; stroke: var(--accent); stroke-width: 1.25" />
      <circle
        v-for="(v, i) in velocities"
        :key="i"
        :cx="cx(i)"
        :cy="y(v)"
        :r="hovered === i ? 4 : 2.75"
        style="fill: var(--accent)"
      />
      <!-- Ends: rings, the handles of min and max -->
      <circle :cx="cx(0)" :cy="y(velocities[0])" r="5.5" style="fill: none; stroke: var(--accent); stroke-width: 1.25" />
      <circle
        v-if="velocities.length > 1"
        :cx="cx(velocities.length - 1)"
        :cy="y(velocities[velocities.length - 1])"
        r="5.5"
        style="fill: none; stroke: var(--accent); stroke-width: 1.25"
      />
    </svg>
    <div class="flex flex-col gap-0.5 text-fg-dim text-[12px]">
      <span class="inline-flex items-center gap-1.5"><span class="w-2 h-2 rounded-full bg-accent shrink-0" />the velocity the layer is recorded at</span>
      <span class="inline-flex items-center gap-1.5"><span class="w-2.5 h-3 rounded-[2px] bg-accent opacity-35 shrink-0" />the velocities you play on the Tonverk that sound this layer</span>
    </div>
    <div class="text-fg-dim text-[12px]">Drag the end dots for min and max, the curve to bend it. Double-click: straight again.</div>
  </div>
</template>
