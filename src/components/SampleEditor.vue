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
  <div class="sample">
    <div class="head">
      <span class="mono dim" style="width: 36px">≥{{ velocity127 }}</span>
      <span class="name mono" :title="store.samplePath(slot)">{{ slot.sample }}</span>
      <span class="dim mono" v-if="info">{{ info.frames }} samples · {{ info.duration_secs.toFixed(2) }} s</span>
      <span class="dim" v-else>file not found</span>
      <button @click="store.play(slot)" title="Play"><Play class="icon" /></button>
    </div>
    <div class="fields">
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
        <label><input type="checkbox" :checked="slot['keep-looping-on-release'] ?? false" @change="setKeep(($event.target as HTMLInputElement).checked)" /> Keep Looping On Release</label>
        <button disabled title="Automatic loop finder: coming later (rustfft)"><Repeat class="icon" />Find Loop</button>
      </template>
    </div>
  </div>
</template>

<style scoped>
.sample { border-top: 1px solid var(--line); padding: 8px 0; }
.head { display: flex; gap: 10px; align-items: center; }
.head .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.head button { padding: 2px 8px; }
.fields { display: flex; gap: 14px; align-items: center; flex-wrap: wrap; margin-top: 6px; color: var(--fg-dim); }
.fields input[type="number"] { width: 100px; margin-left: 4px; }
.fields select { margin-left: 4px; }
</style>
