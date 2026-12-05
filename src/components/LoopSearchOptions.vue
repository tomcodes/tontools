<script setup lang="ts">
/** Find Loop's options, shared by "Find a loop in this sample" and "Find loops for every slot" (one setting). */
import { useEditStore } from "../stores/edit";
import InfoHint from "./InfoHint.vue";

const store = useEditStore();
function setMinLoop(raw: string) {
  const v = parseFloat(raw.replace(",", "."));
  if (Number.isFinite(v)) store.minLoop = Math.min(60, Math.max(0, Math.round(v * 10) / 10));
}
</script>

<template>
  <div class="flex items-center gap-x-3 gap-y-1.5 flex-wrap text-[13px]">
    <label class="flex items-center gap-1.5 cursor-pointer">
      <input type="checkbox" v-model="store.matchTimbre" />Match the timbre
      <InfoHint
        text="Both ends of the loop must also sound equally bright, so a pad that goes from dark to bright does not change colour every time round. When no two points sound alike (a sound that keeps evolving), the loop gets a long crossfade (0.5 to 3 s) that blends one end into the other. Also used to score a copied loop."
      />
    </label>
    <label class="flex items-center gap-1.5">
      Shortest loop
      <input type="text" class="w-12 px-1 py-0.5 text-center tabular-nums" :value="store.minLoop" @change="setMinLoop(($event.target as HTMLInputElement).value)" />
      s
      <InfoHint
        text="A short loop is heard repeating. Find Loop looks for loops at least this long; when the held part of a sample is too short for it, it takes the longest loop the held part allows."
      />
    </label>
  </div>
</template>
