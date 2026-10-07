<script setup lang="ts">
import { computed, ref } from "vue";
import type { VelocityLayer } from "../types";

const props = defineProps<{ layers: VelocityLayer[] }>();
const emit = defineEmits<{ (e: "move", li: number, value127: number): void }>();

const bar = ref<HTMLElement | null>(null);
const dragging = ref<number | null>(null);

const bounds = computed(() => props.layers.map((l) => Math.round(l.velocity * 127)));

function segStyle(li: number) {
  const lo = bounds.value[li];
  const hi = li + 1 < bounds.value.length ? bounds.value[li + 1] : 128;
  return { left: `${(lo / 128) * 100}%`, width: `${((hi - lo) / 128) * 100}%` };
}

function startDrag(li: number, ev: PointerEvent) {
  if (li === 0) return;
  dragging.value = li;
  (ev.target as HTMLElement).setPointerCapture(ev.pointerId);
}
function onMove(ev: PointerEvent) {
  if (dragging.value === null || !bar.value) return;
  const r = bar.value.getBoundingClientRect();
  const v = ((ev.clientX - r.left) / r.width) * 128;
  emit("move", dragging.value, v);
}
function endDrag() {
  dragging.value = null;
}
</script>

<template>
  <div class="vbar" ref="bar" @pointermove="onMove" @pointerup="endDrag" @pointercancel="endDrag">
    <div v-for="(_, li) in layers" :key="li" class="seg" :class="{ odd: li % 2 }" :style="segStyle(li)">
      <span class="seg-label mono">{{ bounds[li] }}</span>
    </div>
    <div
      v-for="(_, li) in layers"
      :key="'h' + li"
      v-show="li > 0"
      class="handle"
      :class="{ active: dragging === li }"
      :style="{ left: `${(bounds[li] / 128) * 100}%` }"
      :title="`Velocity layer ${li + 1} starts at ${bounds[li]}`"
      @pointerdown="startDrag(li, $event)"
    ></div>
    <div class="ticks dim mono"><span>0</span><span>32</span><span>64</span><span>96</span><span>127</span></div>
  </div>
</template>

<style scoped>
.vbar { position: relative; height: 34px; margin: 6px 0 22px; background: var(--bg-3); border-radius: 4px; touch-action: none; }
.seg { position: absolute; top: 0; bottom: 0; background: #2f4f41; border-left: 1px solid var(--bg); overflow: hidden; }
.seg.odd { background: #3a5e4e; }
.seg-label { position: absolute; left: 4px; top: 9px; font-size: 11px; color: var(--fg); }
.handle {
  position: absolute; top: -3px; bottom: -3px; width: 8px; margin-left: -4px;
  background: var(--fg); border-radius: 2px; cursor: ew-resize; opacity: .7;
}
.handle:hover, .handle.active { opacity: 1; background: var(--accent); }
.ticks { position: absolute; top: 38px; left: 0; right: 0; display: flex; justify-content: space-between; font-size: 10px; }
</style>
