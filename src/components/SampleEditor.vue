<script setup lang="ts">
import { Play, Repeat } from "lucide-vue-next";
import { onMounted, ref, watch } from "vue";
import type { SampleSlot, WavInfo } from "../types";
import { useEditStore } from "../stores/edit";

const props = defineProps<{ slot: SampleSlot; velocity127: number }>();
const store = useEditStore();
const info = ref<WavInfo | null>(null);

async function refresh() {
  info.value = await store.infoFor(props.slot);
}
onMounted(refresh);
watch(() => props.slot.sample, refresh);

function setMode(mode: "Forward" | "Off") {
  props.slot["loop-mode"] = mode;
  if (mode === "Forward" && info.value) {
    props.slot["loop-start"] ??= 0;
    props.slot["loop-end"] ??= info.value.frames;
    props.slot["loop-crossfade"] ??= 0;
  }
  store.touch();
}
function setNum(key: "loop-start" | "loop-end" | "loop-crossfade" | "trim-start" | "trim-end", raw: string) {
  const v = raw === "" ? undefined : Math.max(0, Math.round(Number(raw)));
  if (v === undefined) delete props.slot[key];
  else props.slot[key] = v;
  store.touch();
}
function setKeep(v: boolean) {
  props.slot["keep-looping-on-release"] = v;
  store.touch();
}
</script>

<template>
  <div class="border-t border-line py-2">
    <div class="flex gap-2.5 items-center">
      <span class="tabular-nums text-fg-dim w-9">≥{{ velocity127 }}</span>
      <span class="flex-1 truncate tabular-nums" :title="store.samplePath(slot)">{{ slot.sample }}</span>
      <span class="text-fg-dim tabular-nums" v-if="info">{{ info.frames }} samples · {{ info.duration_secs.toFixed(2) }} s</span>
      <span class="text-fg-dim" v-else>file not found</span>
      <button class="px-2 py-0.5" @click="store.play(slot)" title="Play"><Play class="icon" /></button>
    </div>
    <div class="flex gap-3.5 items-center flex-wrap mt-1.5 text-fg-dim [&_input[type=number]]:w-[100px] [&_input]:ml-1 [&_select]:ml-1">
      <label>Loop Mode
        <select :value="slot['loop-mode'] ?? 'Off'" @change="setMode(($event.target as HTMLSelectElement).value as 'Forward' | 'Off')">
          <option value="Off">Off</option>
          <option value="Forward">Forward</option>
        </select>
      </label>
      <template v-if="slot['loop-mode'] === 'Forward'">
        <label>Loop Start <input type="number" min="0" :max="info?.frames" :value="slot['loop-start'] ?? ''" @change="setNum('loop-start', ($event.target as HTMLInputElement).value)" /></label>
        <label>Loop End <input type="number" min="0" :max="info?.frames" :value="slot['loop-end'] ?? ''" @change="setNum('loop-end', ($event.target as HTMLInputElement).value)" /></label>
        <label>Loop Crossfade <input type="number" min="0" :value="slot['loop-crossfade'] ?? ''" @change="setNum('loop-crossfade', ($event.target as HTMLInputElement).value)" /></label>
        <label class="flex items-center gap-1.5"><input type="checkbox" class="ml-0" :checked="slot['keep-looping-on-release'] ?? false" @change="setKeep(($event.target as HTMLInputElement).checked)" /> Keep Looping On Release</label>
        <button disabled title="Automatic loop finder: coming later (rustfft)"><Repeat class="icon" />Find Loop</button>
      </template>
    </div>
  </div>
</template>
