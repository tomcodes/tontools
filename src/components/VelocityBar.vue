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
  <div class="relative h-[34px] mt-1.5 mb-[22px] bg-bg-3 rounded touch-none" ref="bar" @pointermove="onMove" @pointerup="endDrag" @pointercancel="endDrag">
    <div
      v-for="(_, li) in layers"
      :key="li"
      class="absolute top-0 bottom-0 border-l border-bg overflow-hidden"
      :class="li % 2 ? 'bg-accent/45' : 'bg-accent/30'"
      :style="segStyle(li)"
    >
      <span class="absolute left-1 top-[9px] text-[11px] text-fg tabular-nums">{{ bounds[li] }}</span>
    </div>
    <div
      v-for="(_, li) in layers"
      :key="'h' + li"
      v-show="li > 0"
      class="absolute -top-[3px] -bottom-[3px] w-2 -ml-1 rounded-sm cursor-ew-resize hover:opacity-100 hover:bg-accent"
      :class="dragging === li ? 'opacity-100 bg-accent' : 'opacity-70 bg-fg'"
      :style="{ left: `${(bounds[li] / 128) * 100}%` }"
      :title="`Velocity layer ${li + 1} starts at ${bounds[li]}`"
      @pointerdown="startDrag(li, $event)"
    ></div>
    <div class="absolute top-[38px] left-0 right-0 flex justify-between text-[10px] text-fg-dim tabular-nums"><span>0</span><span>32</span><span>64</span><span>96</span><span>127</span></div>
  </div>
</template>
