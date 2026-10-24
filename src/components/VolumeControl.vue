<script setup lang="ts">
import { Volume, Volume1, Volume2, VolumeX } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { applyVolume, level, muted } from "../volume";

onMounted(applyVolume);

const icon = computed(() => (muted.value || level.value === 0 ? VolumeX : level.value < 34 ? Volume : level.value < 67 ? Volume1 : Volume2));

/** Moving the slider unmutes, as on any player. */
function onInput(e: Event) {
  level.value = Number((e.target as HTMLInputElement).value);
  muted.value = false;
}
</script>

<template>
  <div class="flex items-center gap-1 px-1" :title="muted ? 'Muted · click to unmute' : `Volume ${level}% · click to mute`">
    <button class="bg-transparent border-none px-1.5 py-1 text-fg-dim hover:bg-transparent hover:text-fg" @click="muted = !muted" aria-label="Mute">
      <component :is="icon" class="icon" />
    </button>
    <input
      type="range"
      min="0"
      max="100"
      :value="level"
      class="w-24 accent-accent bg-transparent border-none p-0 cursor-pointer"
      :class="{ 'opacity-50': muted }"
      aria-label="Volume"
      @input="onInput"
    />
  </div>
</template>
