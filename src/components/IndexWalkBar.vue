<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { LoaderCircle } from "lucide-vue-next";
import { useCardStore } from "../stores/card";
import { useHealthStore } from "../stores/health";

/**
 * A thin strip under the top bar while the app reads the card by itself: a folder walked for the
 * shared file index (whichever tool asked: the card picked or put back, a Refresh, a backup), then
 * the card check that follows (Health Check, again on every change). Shown only after 200 ms, so a
 * quick walk or check (a card copy on an SSD, a check that only reads what changed) does not flash it.
 */
const card = useCardStore();
const health = useHealthStore();
const shown = ref(false);
let timer: ReturnType<typeof setTimeout> | null = null;

const busy = computed(() => card.walk !== null || health.checking);

watch(busy, (b) => {
  if (timer) clearTimeout(timer);
  timer = null;
  if (b) timer = setTimeout(() => (shown.value = true), 200);
  else shown.value = false;
});

const name = computed(() => {
  const w = card.walk;
  if (!w) return "";
  if (w.root === card.root) return "the card";
  return w.root.split(/[\\/]/).filter(Boolean).pop() ?? w.root;
});

/** What the strip says and how full its bar is (null: unknown, the bar pulses). */
const line = computed<{ text: string; percent: number | null } | null>(() => {
  const w = card.walk;
  if (w) {
    const total = w.total ? ` / ~${w.total.toLocaleString()}` : "";
    return {
      text: `Reading ${name.value}: ${w.done.toLocaleString()}${total} files and folders`,
      percent: w.total ? Math.min(99, Math.round((w.done / w.total) * 100)) : null,
    };
  }
  if (health.checking) {
    const p = health.progress;
    if (!p) return { text: "Checking the card", percent: null };
    const count = p.total ? `: ${p.done.toLocaleString()} / ${p.total.toLocaleString()}` : "";
    return { text: `Checking the card · ${p.phase}${count}`, percent: p.total ? health.percent : null };
  }
  return null;
});
</script>

<template>
  <div class="flex items-center gap-3 px-3 py-1.5 bg-bg-2 border-b border-line text-fg-dim tabular-nums" v-if="shown && line">
    <LoaderCircle class="icon animate-spin shrink-0" />
    <span class="shrink-0">{{ line.text }}</span>
    <div class="progress flex-1 max-w-80">
      <div class="bar" :class="{ 'animate-pulse': line.percent === null }" :style="{ width: (line.percent ?? 100) + '%' }"></div>
    </div>
    <span v-if="line.percent !== null">{{ line.percent }}%</span>
  </div>
</template>
