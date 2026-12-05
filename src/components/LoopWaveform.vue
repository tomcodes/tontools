<script setup lang="ts">
/** A sample slot's waveform with its loop drawn on it: the looped region, its start and end, the
 *  crossfade (the ramp before the loop end, and the frames before the loop start it blends in), the
 *  trims. The loop start, end and crossfade are dragged by their handles, the region by its middle;
 *  on release the start and end move onto the nearest rising zero crossing (Alt held: exactly where
 *  dropped). "Around the loop" zooms onto the loop and its crossfade (kept in localStorage); Ctrl + wheel
 *  (or a pinch) zooms around the pointer, the wheel scrolls, dragging the background or the scroll bar
 *  moves the view, + / − zoom around its middle (a view of its own until a view button is clicked). Under it,
 *  the loop point as heard: the end of the loop (crossfade applied) running into its start. */
import { Maximize2, Minus, Plus, ZoomIn } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { editApi } from "../api";
import type { SampleSlot, SlotPeaks } from "../types";

const props = defineProps<{
  slot: SampleSlot;
  path: string;
  /** Playheads to draw (frames of the sample), faded with their level over the release. */
  cursors?: { frame: number; level: number }[];
}>();
const emit = defineEmits<{ (e: "change"): void }>();

const COLUMNS = 1000;
/** Frames shown each side of the loop point in the seam view (about 8 ms at 48 kHz). */
const SEAM = 400;
/** Shortest loop the handles allow. */
const MIN_LOOP = 64;
/** Fewest frames the view can be zoomed down to. */
const MIN_SPAN = 100;

const overview = ref<SlotPeaks | null>(null);
const error = ref<string | null>(null);
watch(
  () => props.path,
  async (p) => {
    overview.value = null;
    error.value = null;
    try {
      const pk = await editApi.slotPeaks(p, 0, Number.MAX_SAFE_INTEGER, COLUMNS);
      if (p === props.path) overview.value = pk;
    } catch (e) {
      if (p === props.path) error.value = String(e);
    }
  },
  { immediate: true },
);

const frames = computed(() => overview.value?.frames ?? 0);

/** The stretch drawn: the whole sample slot (between its trims: one file may hold every note of a
 *  multi-sample, each slot a stretch of it), or the loop with some room around it. */
const ZOOM_KEY = "tontools.editLoopZoom";
const zoom = ref(localStorage.getItem(ZOOM_KEY) === "1");
watch(zoom, (z) => localStorage.setItem(ZOOM_KEY, z ? "1" : "0"));
const view = ref({ from: 0, to: 1 });
/** A view zoomed or moved by hand (wheel, drag, scroll bar, + / −), else null: the view buttons decide. */
const free = ref<{ from: number; to: number } | null>(null);
watch(() => props.path, () => (free.value = null));
/** The waveform of `view` (the overview itself when it is the whole sample). */
const shown = ref<SlotPeaks | null>(null);
function wantedView() {
  const n = frames.value;
  if (!n) return { from: 0, to: 1 };
  const [lo, hi] = [Math.min(trimStart.value, n - 1), Math.max(trimEnd.value, Math.min(trimStart.value, n - 1) + 1)];
  if (free.value) return clampView(free.value.from, free.value.to);
  if (!zoom.value || !looped.value) return { from: lo, to: hi };
  const rate = overview.value?.sample_rate ?? 48000;
  const margin = Math.max((le.value - ls.value) * 0.15, xf.value * 1.5, rate * 0.02);
  return { from: Math.max(lo, Math.floor(ls.value - xf.value - margin)), to: Math.min(hi, Math.ceil(le.value + margin)) };
}
/** The slot's stretch of the file (between its trims): the farthest the view goes. */
function bounds() {
  const n = Math.max(frames.value, 1);
  const lo = Math.min(trimStart.value, n - 1);
  return { lo, hi: Math.max(trimEnd.value, lo + 1) };
}
/** `from..to` kept inside the slot, at least MIN_SPAN frames (or the whole slot when shorter). */
function clampView(from: number, to: number) {
  const { lo, hi } = bounds();
  const span = Math.min(hi - lo, Math.max(MIN_SPAN, to - from));
  const start = Math.max(lo, Math.min(from, hi - span));
  return { from: Math.round(start), to: Math.round(start + span) };
}
/** A view set by hand: shown at once (the handles and playheads follow), its waveform fetched shortly after. */
function setFree(from: number, to: number) {
  const v = clampView(from, to);
  free.value = v;
  view.value = v;
  scheduleView();
}
function scheduleView() {
  if (viewTimer) clearTimeout(viewTimer);
  viewTimer = setTimeout(updateView, 40);
}
/** Zooms by `factor` (< 1 = in) keeping the frame at `anchor` (0..1 across the view) where it is. */
function zoomBy(factor: number, anchor = 0.5) {
  const { from, to } = view.value;
  const at = from + (to - from) * anchor;
  const span = Math.max(MIN_SPAN, (to - from) * factor);
  setFree(at - span * anchor, at - span * anchor + span);
}
function onWheel(e: WheelEvent) {
  if (!box.value || !frames.value) return;
  const r = box.value.getBoundingClientRect();
  if (e.ctrlKey || e.metaKey) {
    zoomBy(Math.exp(e.deltaY * 0.0025), (e.clientX - r.left) / r.width);
  } else {
    const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    const span = view.value.to - view.value.from;
    setFree(view.value.from + (d / r.width) * span, view.value.to + (d / r.width) * span);
  }
}
/** The scroll bar: where the view sits in the slot, dragged or clicked to move it. */
const bar = computed(() => {
  const { lo, hi } = bounds();
  const len = hi - lo;
  return { left: ((view.value.from - lo) / len) * 100, width: ((view.value.to - view.value.from) / len) * 100 };
});
const track = ref<HTMLElement | null>(null);
let barDrag: { x: number; from: number } | null = null;
function grabBar(e: PointerEvent, onThumb: boolean) {
  if (!track.value) return;
  const r = track.value.getBoundingClientRect();
  const { lo, hi } = bounds();
  const span = view.value.to - view.value.from;
  if (!onThumb) {
    const at = lo + ((e.clientX - r.left) / r.width) * (hi - lo);
    setFree(at - span / 2, at + span / 2);
  }
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  barDrag = { x: e.clientX, from: view.value.from };
}
function moveBar(e: PointerEvent) {
  if (!barDrag || !track.value) return;
  const { lo, hi } = bounds();
  const span = view.value.to - view.value.from;
  const from = barDrag.from + ((e.clientX - barDrag.x) / track.value.getBoundingClientRect().width) * (hi - lo);
  setFree(from, from + span);
}
const showWhole = () => {
  free.value = null;
  zoom.value = false;
  scheduleView();
};
const showLoop = () => {
  free.value = null;
  zoom.value = true;
  scheduleView();
};
let viewTimer: ReturnType<typeof setTimeout> | null = null;
let viewToken = 0;
async function updateView() {
  const v = wantedView();
  const mine = ++viewToken;
  view.value = v;
  if (!overview.value) return;
  if (v.from === 0 && v.to === frames.value) {
    shown.value = overview.value;
    return;
  }
  const path = props.path;
  const pk = await editApi.slotPeaks(path, v.from, v.to, COLUMNS);
  if (path === props.path && mine === viewToken) shown.value = pk;
}
const looped = computed(() => props.slot["loop-mode"] === "Forward" && props.slot["loop-start"] !== undefined && props.slot["loop-end"] !== undefined);
const ls = computed(() => props.slot["loop-start"] ?? 0);
const le = computed(() => props.slot["loop-end"] ?? 0);
const xf = computed(() => Math.min(props.slot["loop-crossfade"] ?? 0, le.value - ls.value));
const trimStart = computed(() => props.slot["trim-start"] ?? 0);
const trimEnd = computed(() => Math.min(props.slot["trim-end"] ?? frames.value, frames.value));
const pct = (f: number) => ((f - view.value.from) / Math.max(1, view.value.to - view.value.from)) * 100;
// The view follows the loop (Find Loop, a typed value, a drop), never during a drag: the handles would run away.
watch([zoom, overview, ls, le, xf, looped, trimStart, trimEnd], () => {
  if (dragging.value && dragging.value !== "pan") return;
  if (free.value && dragging.value === "pan") return;
  if (viewTimer) clearTimeout(viewTimer);
  viewTimer = setTimeout(updateView, 60);
});

/** The playheads as drawn. Inside the crossfade the sound comes from two places at once, as `SlotPlayer`
 *  plays it: the loop's tail fading out, and the same distance before the loop start fading in (a second
 *  head, in the crossfade's colour), which reaches the loop start exactly when the first one wraps there. */
const heads = computed(() => {
  const out: { frame: number; opacity: number; fadingIn: boolean }[] = [];
  for (const c of props.cursors ?? []) {
    const base = 0.25 + 0.75 * c.level;
    const x = xf.value;
    if (looped.value && x > 0 && c.frame > le.value - x && c.frame < le.value) {
      const t = (c.frame - (le.value - x)) / x;
      out.push({ frame: c.frame, opacity: base * (1 - t), fadingIn: false });
      out.push({ frame: c.frame - (le.value - ls.value), opacity: base * t, fadingIn: true });
    } else out.push({ frame: c.frame, opacity: base, fadingIn: false });
  }
  return out;
});

/** The waveform as one SVG path: a vertical stroke per column, from its min to its max. */
const wavePath = computed(() => {
  const o = shown.value;
  if (!o) return "";
  const n = o.max.length;
  const y = (v: number) => (50 - Math.max(-1, Math.min(1, v)) * 48).toFixed(1);
  let d = "";
  for (let i = 0; i < n; i++) {
    const x = (((i + 0.5) / n) * COLUMNS).toFixed(1);
    d += `M${x} ${y(o.max[i])}V${y(o.min[i])}`;
  }
  return d;
});

// ---- Dragging ----
const box = ref<HTMLElement | null>(null);
type Grip = "start" | "end" | "xf" | "move" | "pan";
let drag: { grip: Grip; offset: number; len: number; x?: number; from?: number } | null = null;
const dragging = ref<Grip | null>(null);

function frameAt(clientX: number): number {
  const r = box.value!.getBoundingClientRect();
  const { from, to } = view.value;
  return Math.round(from + Math.max(0, Math.min(1, (clientX - r.left) / r.width)) * (to - from));
}
function set(start: number, end: number, cross: number) {
  props.slot["loop-start"] = start;
  props.slot["loop-end"] = end;
  // The crossfade reads the frames before the loop start: it fits in the loop and after the trim start.
  props.slot["loop-crossfade"] = Math.max(0, Math.min(cross, end - start, start - trimStart.value));
  emit("change");
}
/** Dragging the waveform's background moves the view. */
function grabPan(e: PointerEvent) {
  if (!frames.value || e.button !== 0) return;
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  drag = { grip: "pan", offset: 0, len: 0, x: e.clientX, from: view.value.from };
  dragging.value = "pan";
}
function grab(grip: Grip, e: PointerEvent) {
  if (!looped.value || !frames.value) return;
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  drag = { grip, offset: frameAt(e.clientX) - ls.value, len: le.value - ls.value };
  dragging.value = grip;
}
function move(e: PointerEvent) {
  if (!drag) return;
  if (drag.grip === "pan") {
    const span = view.value.to - view.value.from;
    const from = drag.from! - ((e.clientX - drag.x!) / box.value!.getBoundingClientRect().width) * span;
    return setFree(from, from + span);
  }
  const f = frameAt(e.clientX);
  const [lo, hi] = [trimStart.value, trimEnd.value];
  const cross = props.slot["loop-crossfade"] ?? 0;
  if (drag.grip === "start") set(Math.max(lo, Math.min(f, le.value - MIN_LOOP)), le.value, cross);
  else if (drag.grip === "end") set(ls.value, Math.min(hi, Math.max(f, ls.value + MIN_LOOP)), cross);
  else if (drag.grip === "xf") set(ls.value, le.value, le.value - f);
  else {
    const start = Math.max(lo, Math.min(f - drag.offset, hi - drag.len));
    set(start, start + drag.len, cross);
  }
}
async function drop(e: PointerEvent) {
  if (!drag) return;
  const grip = drag.grip;
  drag = null;
  dragging.value = null;
  if (grip === "pan") return;
  if (e.altKey || grip === "xf") return void updateView();
  const radius = Math.round((overview.value?.sample_rate ?? 48000) * 0.003);
  const [start, end] = await Promise.all([
    grip === "end" ? ls.value : editApi.snapLoopPoint(props.path, ls.value, radius),
    grip === "start" ? le.value : editApi.snapLoopPoint(props.path, le.value, radius),
  ]);
  if (end - start >= MIN_LOOP) set(start, Math.min(end, trimEnd.value), props.slot["loop-crossfade"] ?? 0);
  void updateView();
}

// ---- The loop point as heard ----
const seam = ref<{ heard: number[]; raw: number[]; peak: number } | null>(null);
let seamTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  [() => props.path, ls, le, xf, looped],
  () => {
    if (seamTimer) clearTimeout(seamTimer);
    seamTimer = setTimeout(loadSeam, 60);
  },
  { immediate: true },
);
/** The frames `from..from + SEAM` as one value per frame (mean of the channels), 0 outside the sample. */
async function frameValues(from: number): Promise<number[]> {
  const out = new Array<number>(SEAM).fill(0);
  if (from + SEAM <= 0) return out;
  const pk = await editApi.slotPeaks(props.path, Math.max(0, from), from + SEAM, SEAM);
  for (let i = 0; i < pk.max.length; i++) {
    const k = pk.from + i - from;
    if (k >= 0 && k < SEAM) out[k] = (pk.min[i] + pk.max[i]) / 2;
  }
  return out;
}
async function loadSeam() {
  if (!looped.value) {
    seam.value = null;
    return;
  }
  const [s, e, x, path] = [ls.value, le.value, xf.value, props.path];
  const [tail, before, head] = await Promise.all([frameValues(e - SEAM), frameValues(s - SEAM), frameValues(s)]);
  if (path !== props.path || s !== ls.value || e !== le.value) return;
  // As `SlotPlayer` plays it: over the last `x` frames of the loop, its tail fades into the frames before its start.
  const heard = tail.map((v, k) => {
    const p = e - SEAM + k;
    if (x <= 0 || p <= e - x) return v;
    const t = (p - (e - x)) / x;
    return v * (1 - t) + before[k] * t;
  });
  const all = [...heard, ...head];
  const peak = Math.max(1e-6, ...all.map(Math.abs));
  seam.value = { heard: all, raw: tail, peak };
}
const seamPath = (values: number[], peak: number) =>
  values.map((v, i) => `${i ? "L" : "M"}${i} ${(50 - (v / peak) * 45).toFixed(2)}`).join("");
</script>

<template>
  <div class="flex flex-col gap-2">
    <div class="msg msg-err" v-if="error">{{ error }}</div>
    <div class="flex gap-1.5 items-center" v-if="frames">
      <button class="px-2 py-0.5 text-[12px]" :class="{ primary: !free && (!zoom || !looped) }" @click="showWhole"><Maximize2 class="icon" />Whole sample</button>
      <button v-if="looped" class="px-2 py-0.5 text-[12px]" :class="{ primary: !free && zoom }" @click="showLoop"><ZoomIn class="icon" />Around the loop</button>
      <button class="px-1.5 py-0.5 text-[12px]" title="Zoom in (Ctrl + wheel on the waveform)" @click="zoomBy(0.5)"><Plus class="icon" /></button>
      <button class="px-1.5 py-0.5 text-[12px]" title="Zoom out (Ctrl + wheel on the waveform)" @click="zoomBy(2)"><Minus class="icon" /></button>
      <span class="text-fg-dim text-[12px]">Ctrl + wheel zooms, the wheel or a drag on the background moves</span>
      <span class="text-fg-dim text-[12px] tabular-nums ml-auto" v-if="overview">
        {{ ((view.from - trimStart) / overview.sample_rate).toFixed(2) }} – {{ ((view.to - trimStart) / overview.sample_rate).toFixed(2) }} s<template v-if="trimStart"> from the trim start</template>
      </span>
    </div>
    <div
      ref="box"
      class="relative h-36 rounded bg-bg-3 overflow-hidden select-none touch-none"
      :class="dragging === 'pan' ? 'cursor-grabbing' : 'cursor-grab'"
      @pointerdown="grabPan"
      @pointermove="move"
      @pointerup="drop"
      @pointercancel="drop"
      @wheel.prevent="onWheel"
    >
      <svg class="absolute inset-0 w-full h-full pointer-events-none" viewBox="0 0 100 100" preserveAspectRatio="none">
        <line x1="0" y1="50" x2="100" y2="50" class="stroke-line" stroke-width="1" vector-effect="non-scaling-stroke" />
      </svg>
      <!-- The waveform fetched last, placed where its frames are in the view (it may lag a moving view) -->
      <svg
        v-if="shown"
        class="absolute inset-y-0 h-full pointer-events-none"
        :style="{ left: pct(shown.from) + '%', width: pct(shown.to) - pct(shown.from) + '%' }"
        :viewBox="`0 0 ${COLUMNS} 100`"
        preserveAspectRatio="none"
      >
        <path :d="wavePath" class="stroke-fg-dim" stroke-width="1" vector-effect="non-scaling-stroke" />
      </svg>
      <template v-if="frames">
        <!-- Trimmed off -->
        <div class="absolute inset-y-0 left-0 bg-bg/60" :style="{ width: pct(trimStart) + '%' }"></div>
        <div class="absolute inset-y-0 right-0 bg-bg/60" :style="{ width: 100 - pct(trimEnd) + '%' }"></div>
        <template v-if="looped">
          <!-- What the crossfade blends in, before the loop start -->
          <div v-if="xf > 0" class="absolute inset-y-0 bg-warn/15" :style="{ left: pct(ls - xf) + '%', width: pct(ls) - pct(ls - xf) + '%' }" title="Blended in by the crossfade"></div>
          <!-- The loop, dragged by its middle -->
          <div
            class="absolute inset-y-0 bg-accent/20 border-x-2 border-accent cursor-grab"
            :class="{ 'cursor-grabbing': dragging === 'move' }"
            :style="{ left: pct(ls) + '%', width: pct(le) - pct(ls) + '%' }"
            title="Drag to move the loop"
            @pointerdown.prevent.stop="grab('move', $event)"
          ></div>
          <!-- The crossfade ramp, ending at the loop end -->
          <svg v-if="xf > 0" class="absolute top-0 h-full pointer-events-none" :style="{ left: pct(le - xf) + '%', width: pct(le) - pct(le - xf) + '%' }" viewBox="0 0 10 10" preserveAspectRatio="none">
            <polygon points="0,10 10,0 10,10" class="fill-warn/30" />
            <line x1="0" y1="10" x2="10" y2="0" class="stroke-warn" stroke-width="1.5" vector-effect="non-scaling-stroke" />
          </svg>
          <!-- Handles: start, end, crossfade -->
          <div class="absolute inset-y-0 w-3 -ml-1.5 cursor-ew-resize z-10 flex items-start justify-center" :style="{ left: pct(ls) + '%' }" title="Loop start" @pointerdown.prevent.stop="grab('start', $event)">
            <span class="mt-0.5 px-1 rounded-sm text-[10px] bg-accent text-on-accent">S</span>
          </div>
          <div class="absolute inset-y-0 w-3 -ml-1.5 cursor-ew-resize z-10 flex items-start justify-center" :style="{ left: pct(le) + '%' }" title="Loop end" @pointerdown.prevent.stop="grab('end', $event)">
            <span class="mt-0.5 px-1 rounded-sm text-[10px] bg-accent text-on-accent">E</span>
          </div>
          <div class="absolute bottom-0 w-3 h-5 -ml-1.5 cursor-ew-resize z-10 flex items-end justify-center" :style="{ left: pct(le - xf) + '%' }" title="Loop crossfade: drag left to lengthen it" @pointerdown.prevent.stop="grab('xf', $event)">
            <span class="mb-0.5 px-1 rounded-sm text-[10px] bg-warn text-on-accent">X</span>
          </div>
        </template>
      </template>
      <div v-else-if="!error" class="absolute inset-0 flex items-center justify-center text-fg-dim">Reading the sample…</div>
      <!-- Playheads -->
      <template v-if="frames">
        <div
          v-for="(h, i) in heads"
          :key="i"
          class="absolute inset-y-0 w-0.5 -ml-px pointer-events-none z-20"
          :class="h.fadingIn ? 'bg-warn' : 'bg-fg'"
          :style="{ left: pct(h.frame) + '%', opacity: h.opacity }"
          :title="h.fadingIn ? 'Fading in: the frames before the loop start, blended in by the crossfade' : undefined"
        ></div>
      </template>
    </div>
    <!-- Where the view sits in the sample slot -->
    <div
      v-if="frames && bar.width < 99.9"
      ref="track"
      class="relative h-2.5 rounded bg-bg-3 cursor-pointer touch-none"
      @pointerdown="grabBar($event, false)"
      @pointermove="moveBar"
      @pointerup="barDrag = null"
      @pointercancel="barDrag = null"
    >
      <div
        class="absolute inset-y-0 rounded bg-fg-dim/60 hover:bg-fg-dim cursor-grab"
        :style="{ left: bar.left + '%', width: Math.max(bar.width, 1) + '%' }"
        @pointerdown.stop="grabBar($event, true)"
        @pointermove="moveBar"
        @pointerup="barDrag = null"
        @pointercancel="barDrag = null"
      ></div>
    </div>

    <div class="flex gap-3 items-stretch" v-if="looped">
      <div class="relative h-20 flex-1 rounded bg-bg-3 overflow-hidden">
        <svg v-if="seam" class="absolute inset-0 w-full h-full" :viewBox="`0 0 ${SEAM * 2} 100`" preserveAspectRatio="none">
          <line x1="0" y1="50" :x2="SEAM * 2" y2="50" class="stroke-line" stroke-width="1" vector-effect="non-scaling-stroke" />
          <path v-if="xf > 0" :d="seamPath(seam.raw, seam.peak)" class="stroke-fg-dim fill-none" stroke-dasharray="3 3" stroke-width="1" vector-effect="non-scaling-stroke" />
          <path :d="seamPath(seam.heard, seam.peak)" class="stroke-accent fill-none" stroke-width="1.5" vector-effect="non-scaling-stroke" />
          <line :x1="SEAM" y1="0" :x2="SEAM" y2="100" class="stroke-warn" stroke-width="1" stroke-dasharray="4 3" vector-effect="non-scaling-stroke" />
        </svg>
        <span class="absolute left-1.5 top-1 text-[10px] text-fg-dim">← end of the loop</span>
        <span class="absolute right-1.5 top-1 text-[10px] text-fg-dim">start of the loop →</span>
      </div>
      <div class="w-56 text-[12px] text-fg-dim self-center">
        The loop point as heard, {{ Math.round((SEAM / (overview?.sample_rate ?? 48000)) * 1000) }} ms each side: the
        line should run on without a jump.<template v-if="xf > 0"> Dashed: the loop end without the crossfade.</template>
      </div>
    </div>
    <div class="text-fg-dim text-[12px]" v-if="looped">
      Drag S and E to move the loop start and end, the loop by its middle, X to set the crossfade. They land on the
      nearest zero crossing; hold Alt to place them exactly.
    </div>
  </div>
</template>
