<script setup lang="ts">
import { ChevronDown, ChevronRight, FileAudio, Folder, FolderOpen, LoaderCircle, Play, RefreshCw, Repeat, Search, Square } from "lucide-vue-next";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { WAVE_POINTS, useSamplesStore } from "../stores/samples";
import NoCard from "../components/NoCard.vue";
import { formatBytes, formatDuration } from "../format";

const store = useSamplesStore();
const listEl = ref<HTMLElement | null>(null);

const fileName = (rel: string) => rel.split("/").pop() ?? rel;
const folderOf = (rel: string) => rel.split("/").slice(0, -1).join("/");
/** Short samples get hundredths of a second: most of the card is under ten seconds. */
const lengthText = (s: number | null) => (s === null ? "" : s < 10 ? `${s.toFixed(2)} s` : formatDuration(s));
function seconds(rel: string): number | null {
  const m = store.metas.get(rel)?.meta;
  return m && m.frames !== null ? m.frames / m.sample_rate : null;
}
const rootLabel = (name: string) => (name === "Elektron" ? "Elektron (factory library)" : name);

const loopTitle = computed(() =>
  store.loopOverride !== null
    ? `Loop forced ${store.loopOverride ? "on" : "off"} (L). Back to auto from the details below.`
    : `Loop chosen automatically${store.loopHint ? `: ${store.loopHint.reason}` : ""}. Click (or L) to force it.`,
);

const selectedFile = computed(() => (store.selected ? store.byRel.get(store.selected) ?? null : null));
const selectedMeta = computed(() => (store.selected ? store.metas.get(store.selected)?.meta ?? null : null));

/** Waveform as one SVG path: a vertical stroke per column, from its min to its max. */
const wavePath = computed(() =>
  (store.wave?.peaks ?? []).map(([lo, hi], i) => `M${i + 0.5} ${50 - hi * 48}V${50 - lo * 48 + 0.01}`).join(""),
);
const playheadX = computed(() => {
  const w = store.wave;
  if (!w || store.position === null || !w.frames) return null;
  return Math.min(1, (store.position * w.sample_rate) / w.frames) * WAVE_POINTS;
});

/** Mouse position over the waveform as a fraction of its width, for the "play from here" line. */
const hover = ref<number | null>(null);
const fractionOf = (e: MouseEvent) => {
  const box = (e.currentTarget as Element).getBoundingClientRect();
  return box.width ? (e.clientX - box.left) / box.width : 0;
};
const onWaveHover = (e: MouseEvent) => (hover.value = fractionOf(e));
const onWaveClick = (e: MouseEvent) => void store.seek(fractionOf(e));

function clickRow(key: string, kind: "folder" | "file") {
  if (kind === "folder") {
    store.cursor = key;
    store.toggle(key);
  } else store.pick(key);
}

// Keyboard navigation keeps the highlighted row on screen.
watch(
  () => store.cursor,
  async (key) => {
    await nextTick();
    if (key) listEl.value?.querySelector(`[data-key="${CSS.escape(key)}"]`)?.scrollIntoView({ block: "nearest" });
  },
);

function onKey(e: KeyboardEvent) {
  const target = e.target as HTMLInputElement | null;
  if (target?.type === "range") return; // the volume slider keeps its keys
  const typing = target?.tagName === "INPUT";
  const handled = () => e.preventDefault();
  switch (e.key) {
    case "ArrowDown":
    case "ArrowUp":
      handled();
      store.move(e.key === "ArrowDown" ? 1 : -1);
      break;
    case "ArrowRight":
      if (typing) return;
      handled();
      store.right();
      break;
    case "ArrowLeft":
      if (typing) return;
      handled();
      store.left();
      break;
    case "Enter":
      handled();
      store.activate();
      break;
    case " ":
      if (typing) return;
      handled();
      store.activate();
      break;
    case "Escape":
      store.stop();
      break;
    case "l":
    case "L":
      if (typing) return;
      handled();
      store.toggleLoop();
      break;
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKey);
  void store.detect();
});
// Leaving the tool stops the sound.
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  store.stop();
});
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-[460px] shrink-0">
        <NoCard v-if="!store.card" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <div class="relative">
            <Search class="icon absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-dim" />
            <input v-model="store.query" class="w-full pl-8" placeholder="Search the card by name or folder" />
          </div>
          <div class="text-fg-dim" v-if="store.listing">Listing the card…</div>
          <div ref="listEl" class="list-box h-[68vh] flex flex-col select-none" v-else-if="store.rows.length">
            <div
              v-for="r in store.rows"
              :key="r.key"
              :data-key="r.key"
              class="flex items-center gap-1 py-px pr-1 rounded-[3px] cursor-pointer min-w-0"
              :class="store.cursor === r.key ? 'bg-accent text-on-accent' : 'hover:bg-bg-3'"
              :style="{ paddingLeft: 2 + r.depth * 14 + 'px' }"
              :title="r.key"
              @click="clickRow(r.key, r.kind)"
            >
              <template v-if="r.kind === 'folder'">
                <span class="w-4 shrink-0 inline-flex" @click.stop="store.cursor = r.key; store.toggle(r.key)">
                  <ChevronDown v-if="store.expanded.has(r.key)" class="icon" /><ChevronRight v-else class="icon" />
                </span>
                <FolderOpen v-if="store.expanded.has(r.key)" class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                <Folder v-else class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                <span class="truncate flex-1">{{ r.depth === 0 ? rootLabel(r.name) : r.name }}</span>
                <span class="tabular-nums text-[12px]" :class="store.cursor === r.key ? '' : 'text-fg-dim'">{{ r.node?.total }}</span>
              </template>
              <template v-else>
                <span class="w-4 shrink-0"></span>
                <Square v-if="store.playing && store.selected === r.key" class="icon shrink-0" />
                <FileAudio v-else class="icon shrink-0" :class="store.cursor === r.key ? '' : 'text-fg-dim'" />
                <span class="truncate flex-1" :class="{ 'opacity-60': store.metas.get(r.key)?.error && store.cursor !== r.key }">{{ r.name }}</span>
                <span class="tabular-nums text-[12px]" :class="store.cursor === r.key ? '' : 'text-fg-dim'">{{ lengthText(seconds(r.key)) }}</span>
              </template>
            </div>
          </div>
          <div class="text-fg-dim" v-else-if="store.searching">No sample matches.</div>
          <div class="text-fg-dim" v-else-if="store.listedFor">No audio file on the card.</div>
          <div class="flex gap-2.5 items-center">
            <button :disabled="store.listing" @click="store.list()"><RefreshCw class="icon" />Refresh</button>
            <span class="text-fg-dim tabular-nums" v-if="store.searching">{{ store.rows.length }}<template v-if="store.rows.length >= 500">+</template> result(s)</span>
            <span class="text-fg-dim tabular-nums" v-else-if="store.listedFor">{{ store.files.length }} samples</span>
          </div>
          <div class="text-fg-dim text-[12px]">
            ↑ ↓ move (a sample plays as soon as it is highlighted) · → open a folder · ← close it or go up · Enter / Space open, play or stop · L loop · Esc stops
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1" v-if="store.card">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

        <div class="panel flex flex-col gap-2" v-if="store.selected">
          <div class="flex items-center gap-2.5 min-w-0">
            <button class="shrink-0" @click="store.playing ? store.stop() : store.play(store.selected!)">
              <Square v-if="store.playing" class="icon" /><Play v-else class="icon" />{{ store.playing ? "Stop" : "Play" }}
            </button>
            <button class="shrink-0" :class="{ primary: store.looped }" :aria-pressed="store.looped" :title="loopTitle" @click="store.toggleLoop()">
              <Repeat class="icon" />Loop<span v-if="store.loopOverride === null" class="text-[10px] uppercase tracking-[.06em] opacity-75">auto</span>
            </button>
            <div class="flex flex-col min-w-0 flex-1" :title="store.selected">
              <span class="break-all">{{ fileName(store.selected) }}</span>
              <span class="text-fg-dim text-[12px] break-all">{{ folderOf(store.selected) }}</span>
            </div>
          </div>
          <div class="h-32 bg-bg-3 rounded relative flex items-center justify-center">
            <LoaderCircle v-if="store.loadingWave" class="icon animate-spin text-fg-dim" />
            <svg
              v-else-if="store.wave"
              class="w-full h-full text-accent cursor-pointer"
              :viewBox="`0 0 ${WAVE_POINTS} 100`"
              preserveAspectRatio="none"
              @click="onWaveClick"
              @mousemove="onWaveHover"
              @mouseleave="hover = null"
            >
              <path :d="wavePath" stroke="currentColor" stroke-width="1" fill="none" vector-effect="non-scaling-stroke" />
              <line v-if="hover !== null" :x1="hover * WAVE_POINTS" :x2="hover * WAVE_POINTS" y1="0" y2="100" class="text-fg-dim" stroke="currentColor" stroke-width="1" stroke-dasharray="3 3" vector-effect="non-scaling-stroke" />
              <line v-if="playheadX !== null" :x1="playheadX" :x2="playheadX" y1="0" y2="100" class="text-fg" stroke="currentColor" stroke-width="1.5" vector-effect="non-scaling-stroke" />
            </svg>
            <span v-else-if="store.auditionError" class="text-bad px-3 text-center">{{ store.auditionError }}</span>
            <span v-if="store.wave && !store.wave.complete" class="absolute top-1 right-2 text-[11px] text-fg-dim">Reading…</span>
          </div>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
            <template v-if="selectedMeta">
              <span class="text-fg-dim">Length</span><span>{{ lengthText(seconds(store.selected)) }}</span>
              <span class="text-fg-dim">Format</span>
              <span>
                {{ selectedMeta.sample_rate / 1000 }} kHz · {{ selectedMeta.channels === 1 ? "mono" : selectedMeta.channels === 2 ? "stereo" : `${selectedMeta.channels} ch` }}<template v-if="selectedMeta.bits_per_sample"> · {{ selectedMeta.bits_per_sample }}-bit</template>
                <span class="text-warn" v-if="selectedMeta.sample_rate !== 48000"> · not 48 kHz</span>
              </span>
            </template>
            <template v-if="selectedFile"><span class="text-fg-dim">Size</span><span>{{ formatBytes(selectedFile.size) }}</span></template>
            <span class="text-fg-dim">Loop</span>
            <span>
              <template v-if="store.loopOverride !== null">
                forced {{ store.loopOverride ? "on" : "off" }} ·
                <a href="#" class="text-accent no-underline hover:underline" @click.prevent="store.autoLoop()">back to auto</a>
              </template>
              <template v-else-if="store.loopHint">
                {{ store.loopHint.looped ? "on" : "off" }}: {{ store.loopHint.reason }}<span class="text-fg-dim" v-if="store.loopHint.source === 'name'"> (a guess)</span>
              </template>
              <template v-else-if="store.wave">off: no clue in the file or its name</template>
            </span>
            <span class="text-fg-dim">Used</span>
            <span>
              <template v-if="store.isUsed(store.selected) === true">by a project, a .elmulti or a preset</template>
              <template v-else-if="store.isUsed(store.selected) === false">not by any project, .elmulti or preset</template>
              <template v-else><span class="text-fg-dim">reading the projects…</span></template>
            </span>
          </div>
        </div>

        <div class="panel flex flex-col gap-2" v-if="store.cursorFolder">
          <h3 class="break-all">{{ store.cursorFolder.parent ? store.cursorFolder.name : rootLabel(store.cursorFolder.name) }}</h3>
          <div class="text-fg-dim text-[12px] break-all" v-if="store.cursorFolder.parent">{{ store.cursorFolder.rel }}</div>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
            <span class="text-fg-dim">Samples</span><span>{{ store.cursorFolder.total }}</span>
            <span class="text-fg-dim">Size</span><span>{{ formatBytes(store.cursorFolder.bytes) }}</span>
          </div>
        </div>

        <div class="text-fg-dim" v-if="!store.selected && !store.cursorFolder && store.listedFor">Pick a sample on the left to listen to it.</div>
      </div>
    </div>
  </div>
</template>
