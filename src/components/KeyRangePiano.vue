<script setup lang="ts">
import { computed, ref } from "vue";
import { noteName } from "../format";
import { useMidiStore } from "../stores/midi";

/** A piano from C0 to C8 (wider when the range goes past it): the key range highlighted, the keys that will be
 * sampled dotted, the keys held on the MIDI keyboard lit. Click or drag on it to move the nearer end of the range. */
const props = defineProps<{ low: number; high: number; sampled: number[] }>();
const emit = defineEmits<{ "update:low": [value: number]; "update:high": [value: number] }>();

const WHITE = [0, 2, 4, 5, 7, 9, 11];
const isWhite = (p: number) => WHITE.includes(p % 12);
const W = 20; // white key width, in viewBox units
const H = 84;
const BW = 12; // black key width
const BH = 52;

/** The keys drawn: C0..C8, stretched down to a C and up to a white key (G9 at most) when the range goes past them. */
const span = computed(() => {
  let lo = Math.min(12, props.low);
  let hi = Math.max(108, props.high);
  while (lo % 12 !== 0) lo--;
  while (!isWhite(hi) && hi < 127) hi++;
  return { lo, hi };
});

interface Key {
  pitch: number;
  x: number;
  white: boolean;
}

const keys = computed(() => {
  const out: Key[] = [];
  let wi = 0;
  for (let p = span.value.lo; p <= span.value.hi; p++) {
    if (isWhite(p)) out.push({ pitch: p, x: wi++ * W, white: true });
    else out.push({ pitch: p, x: wi * W - BW / 2, white: false });
  }
  return out;
});
const whites = computed(() => keys.value.filter((k) => k.white));
const blacks = computed(() => keys.value.filter((k) => !k.white));
const width = computed(() => whites.value.length * W);
const sampledSet = computed(() => new Set(props.sampled));
const inRange = (p: number) => p >= props.low && p <= props.high;
const midi = useMidiStore();
/** Held on the MIDI keyboard. */
const held = (p: number) => midi.notes.has(p);
function whiteFill(p: number): string {
  if (held(p)) return "var(--accent)";
  return inRange(p) ? "color-mix(in srgb, var(--accent) 45%, var(--key-white))" : "var(--key-white)";
}
function blackFill(p: number): string {
  if (held(p)) return "var(--accent)";
  return inRange(p) ? "color-mix(in srgb, var(--accent) 55%, var(--key-black))" : "var(--key-black)";
}

const svg = ref<SVGSVGElement | null>(null);
/** The end being dragged. */
let dragging: "low" | "high" | null = null;

function pitchAt(e: PointerEvent): number | null {
  const el = svg.value;
  if (!el) return null;
  const r = el.getBoundingClientRect();
  const x = ((e.clientX - r.left) / r.width) * width.value;
  const y = ((e.clientY - r.top) / r.height) * H;
  if (y <= BH) {
    const b = blacks.value.find((k) => x >= k.x && x <= k.x + BW);
    if (b) return b.pitch;
  }
  const i = Math.min(whites.value.length - 1, Math.max(0, Math.floor(x / W)));
  return whites.value[i]?.pitch ?? null;
}

function move(p: number) {
  if (dragging === "low") emit("update:low", Math.min(p, props.high));
  else if (dragging === "high") emit("update:high", Math.max(p, props.low));
}

function down(e: PointerEvent) {
  const p = pitchAt(e);
  if (p === null) return;
  dragging = Math.abs(p - props.low) <= Math.abs(p - props.high) ? "low" : "high";
  if (p < props.low) dragging = "low";
  if (p > props.high) dragging = "high";
  try {
    svg.value?.setPointerCapture(e.pointerId);
  } catch {
    // no active pointer (a synthetic event): the drag still works inside the keyboard
  }
  move(p);
}
function over(e: PointerEvent) {
  if (!dragging) return;
  const p = pitchAt(e);
  if (p !== null) move(p);
}
function up() {
  dragging = null;
}

/** x of the left / right edge of a key, for the range handles. */
const edge = (p: number, side: "left" | "right") => {
  const k = keys.value.find((k) => k.pitch === p);
  if (!k) return 0;
  const w = k.white ? W : BW;
  return side === "left" ? k.x : k.x + w;
};
</script>

<template>
  <svg
    ref="svg"
    :viewBox="`0 0 ${width} ${H + 16}`"
    class="w-full h-auto select-none cursor-pointer touch-none"
    role="slider"
    :aria-label="`Key range ${noteName(low)} to ${noteName(high)}`"
    @pointerdown="down"
    @pointermove="over"
    @pointerup="up"
    @pointercancel="up"
  >
    <!-- White keys -->
    <g v-for="k in whites" :key="k.pitch">
      <rect
        :x="k.x + 0.5"
        y="0.5"
        :width="W - 1"
        :height="H - 1"
        rx="2"
        :style="{ fill: whiteFill(k.pitch), opacity: inRange(k.pitch) || held(k.pitch) ? 1 : 0.4 }"
        style="stroke: var(--line); stroke-width: 1"
      />
      <circle v-if="sampledSet.has(k.pitch)" :cx="k.x + W / 2" :cy="H - 10" r="3.5" style="fill: var(--key-black)" />
      <text
        v-if="k.pitch % 12 === 0"
        :x="k.x + W / 2"
        :y="H + 13"
        text-anchor="middle"
        style="fill: var(--fg-dim); font-size: 10px"
      >{{ noteName(k.pitch) }}</text>
    </g>
    <!-- Black keys -->
    <g v-for="k in blacks" :key="k.pitch">
      <rect
        :x="k.x"
        y="0"
        :width="BW"
        :height="BH"
        rx="1.5"
        :style="{ fill: blackFill(k.pitch) }"
      />
      <circle v-if="sampledSet.has(k.pitch)" :cx="k.x + BW / 2" :cy="BH - 9" r="3" style="fill: var(--key-white)" />
    </g>
    <!-- Range ends -->
    <rect :x="edge(low, 'left') - 1.5" y="0" width="3" :height="H" rx="1.5" style="fill: var(--accent)" />
    <rect :x="edge(high, 'right') - 1.5" y="0" width="3" :height="H" rx="1.5" style="fill: var(--accent)" />
  </svg>
</template>
