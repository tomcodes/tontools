<script setup lang="ts">
import { Download, FileMusic, FolderOpen, Play, RotateCcw, Square } from "lucide-vue-next";
import { computed, onMounted, onUnmounted } from "vue";
import { open, save } from "@tauri-apps/plugin-dialog";
import { usePreviewStore } from "../stores/preview";
import { useCardStore } from "../stores/card";
import { formatDuration, noteName } from "../format";

const store = usePreviewStore();
const card = useCardStore();
onMounted(store.init);
// Leaving the Preview stops the sound.
onUnmounted(store.stop);

async function pickFolder() {
  const dir = await open({ directory: true, title: "Folder holding .elmulti files" });
  if (typeof dir === "string") store.setFolder(dir);
}

async function pickFile() {
  const file = await open({ multiple: false, title: "Open a multi-sample", filters: [{ name: "Elektron multi-sample", extensions: ["elmulti"] }] });
  if (typeof file === "string") store.openFile(file);
}

async function exportWav() {
  const name = (store.selectedEntry?.name ?? "preview").replace(/\s+/g, "_");
  const path = await save({ title: "Export preview as WAV", defaultPath: `${name}_${store.template}.wav`, filters: [{ name: "WAV", extensions: ["wav"] }] });
  if (typeof path === "string") await store.exportWav(path);
}

const currentTemplate = computed(() => store.templates.find((t) => t.id === store.template));

/** Velocity 1–127 → colour: cool and dim for soft notes, warm and bright for loud ones. */
function velocityColor(v: number): string {
  const t = Math.max(0, Math.min(1, (v - 1) / 126));
  const hue = 205 - t * 175; // blue → orange
  const light = 38 + t * 27;
  return `hsl(${hue.toFixed(0)} 75% ${light.toFixed(0)}%)`;
}
const legend = [8, 32, 64, 96, 127];

/** Piano-roll geometry: beats on x, MIDI notes on y, colour by velocity. Shown as soon as a
 *  sequence is chosen; after a render it is the same notes. */
const roll = computed(() => {
  const seq = store.sequence;
  if (!seq || !seq.events.length) return null;
  const end = Math.max(...seq.events.map((e) => e.beat + e.beats), 1);
  const lo = Math.min(...seq.events.map((e) => e.note));
  const hi = Math.max(...seq.events.map((e) => e.note));
  const rows = hi - lo + 1;
  const h = Math.max(rows * 6, 60);
  const secs = (end * 60) / store.bpm;
  return {
    width: 100,
    height: h,
    rowH: h / rows,
    notes: seq.events.map((e) => ({
      x: (e.beat / end) * 100,
      w: Math.max((e.beats / end) * 100, 0.4),
      y: (hi - e.note) * (h / rows),
      color: velocityColor(e.velocity),
      title: `${noteName(e.note)} · velocity ${e.velocity} · beat ${e.beat.toFixed(2)} · ${e.beats.toFixed(2)} beats`,
    })),
    lo,
    hi,
    end,
    secs,
    count: seq.events.length,
  };
});

/** Playhead on the piano roll, in percent of the width: the audio position converted to beats at
 *  the render's BPM (the roll is drawn at the current BPM field, which matches the last render
 *  unless it was edited since). */
const playhead = computed(() => {
  const r = roll.value;
  const pos = store.position;
  if (!r || pos === null || !store.result) return null;
  const beat = (pos * store.bpm) / 60;
  return { x: Math.min(100, (beat / r.end) * 100), secs: pos };
});

/** Click (or drag) on the roll moves the playhead there. */
let scrubbing = false;
function seekAt(e: PointerEvent) {
  const r = roll.value;
  if (!r || !store.result) return;
  const box = (e.currentTarget as SVGElement).getBoundingClientRect();
  const frac = Math.max(0, Math.min(1, (e.clientX - box.left) / box.width));
  void store.seek(frac * r.secs);
}
function onPointerDown(e: PointerEvent) {
  if (!store.result) return;
  scrubbing = true;
  (e.currentTarget as SVGElement).setPointerCapture(e.pointerId);
  seekAt(e);
}
function onPointerMove(e: PointerEvent) {
  if (scrubbing) seekAt(e);
}
function onPointerUp() {
  scrubbing = false;
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-90 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>Multi-samples</h3>
          <div v-if="store.cardFolder" class="flex flex-col gap-1.5">
            <button class="justify-start text-left" :class="{ primary: store.followsCard }" @click="store.setFolder(store.cardFolder)" :title="store.cardFolder">
              {{ card.label }} <span class="text-fg-dim tabular-nums">Multi-sampled Instruments</span>
            </button>
          </div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button @click="pickFolder"><FolderOpen class="icon" />Folder…</button>
            <button @click="pickFile"><FileMusic class="icon" />Open .elmulti…</button>
          </div>
          <input v-model="store.filter" placeholder="Filter" v-if="store.multis.length > 8" />
          <div class="flex flex-col gap-1 max-h-[60vh] overflow-auto" v-if="store.visibleMultis.length">
            <button v-for="m in store.visibleMultis" :key="m.path" class="justify-start text-left gap-2" :class="{ primary: store.selected === m.path }" @click="store.select(m.path)" :title="m.path">
              <span class="truncate flex-1">{{ m.name }}</span>
              <span class="text-fg-dim tabular-nums" v-if="m.key_zones">{{ m.key_zones }} zones</span>
            </button>
          </div>
          <div class="text-fg-dim" v-else-if="store.folder">No .elmulti found in this folder.</div>
          <div class="text-fg-dim" v-else>Pick the card, a folder, or one .elmulti file.</div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="panel flex flex-col gap-2.5">
          <h3>Sequence</h3>
          <div class="flex gap-1.5 flex-wrap">
            <button v-for="t in store.templates" :key="t.id" :class="{ primary: store.template === t.id }" @click="store.setTemplate(t.id)">{{ t.title }}</button>
          </div>
          <div class="text-fg-dim" v-if="currentTemplate">{{ currentTemplate.description }}</div>
          <div class="flex gap-4 items-center">
            <label class="flex gap-1.5 items-center">BPM <input type="number" class="w-[70px]" v-model.number="store.bpm" min="20" max="400" step="1" /></label>
            <label class="flex gap-1.5 items-center">Release <input type="number" class="w-[70px]" v-model.number="store.releaseSecs" min="0.01" max="5" step="0.1" /> s</label>
            <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" v-model="store.looped" /> Loop until Stop</label>
          </div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.selected || store.rendering" @click="store.play(false)">
              <Play class="icon" />
              {{ store.rendering ? "Rendering…" : "Render & play" }}
            </button>
            <button :disabled="!store.result" @click="store.replay()"><RotateCcw class="icon" />Play again</button>
            <button :disabled="!store.result" @click="store.stop()"><Square class="icon" />Stop</button>
            <button :disabled="!store.result" @click="exportWav"><Download class="icon" />Export WAV…</button>
          </div>
          <div class="text-fg-dim">
            Raw samples, no filter or effect. Notes go to the nearest key zone and the highest velocity layer under their
            velocity; loops and trims from the .elmulti are honoured. While playing, pick another multi-sample or sequence
            to switch at the same position: renders are kept in memory for the session, so a second switch is instant.
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="roll">
          <h3>
            Notes · {{ roll.count }} · {{ formatDuration(roll.secs) }} at {{ store.bpm }} BPM
            <template v-if="store.sequence"> · multi-sample covers {{ noteName(store.sequence.low) }} – {{ noteName(store.sequence.high) }}</template>
          </h3>
          <svg
            class="w-full h-[180px] bg-bg-3 rounded"
            :class="{ 'cursor-col-resize': store.result }"
            :viewBox="`0 0 ${roll.width} ${roll.height}`"
            preserveAspectRatio="none"
            @pointerdown="onPointerDown"
            @pointermove="onPointerMove"
            @pointerup="onPointerUp"
            @pointercancel="onPointerUp"
          >
            <rect v-for="(n, i) in roll.notes" :key="i" :x="n.x" :y="n.y" :width="n.w" :height="roll.rowH" :fill="n.color" rx="0.2">
              <title>{{ n.title }}</title>
            </rect>
            <template v-if="playhead">
              <rect class="fill-fg opacity-[.06]" x="0" y="0" :width="playhead.x" :height="roll.height" />
              <line class="stroke-fg opacity-90" style="stroke-width: 1.5px" :x1="playhead.x" :x2="playhead.x" y1="0" :y2="roll.height" vector-effect="non-scaling-stroke" />
            </template>
          </svg>
          <div class="progress" :title="playhead ? formatDuration(playhead.secs) : store.result ? 'click the notes above to move the playhead' : 'not playing'">
            <div class="bar transition-none" :style="{ width: (playhead?.x ?? 0) + '%' }"></div>
          </div>
          <div class="text-fg-dim tabular-nums flex justify-between items-center gap-3">
            <span>{{ noteName(roll.lo) }} – {{ noteName(roll.hi) }}</span>
            <span class="inline-flex items-center gap-1">
              velocity
              <span v-for="v in legend" :key="v" class="inline-block w-3.5 h-2.5 rounded-sm" :style="{ background: velocityColor(v) }" :title="`velocity ${v}`"></span>
              <span>8 → 127</span>
            </span>
            <span v-if="playhead">{{ formatDuration(playhead.secs) }} / {{ formatDuration(roll.secs) }}</span>
            <span v-else>{{ roll.end.toFixed(0) }} beats</span>
          </div>
        </div>

        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="panel flex flex-col gap-2.5" v-if="store.rendering">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums">
            <template v-if="store.progress">{{ store.progress.phase }}: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template>
            <template v-else>Starting…</template>
          </div>
        </div>

        <template v-if="store.result">
          <div class="grid grid-cols-3 gap-3">
            <div class="stat">
              <div class="stat-value">{{ formatDuration(store.result.info.duration_secs) }}</div>
              <div class="stat-label">{{ store.result.cached ? "from cache" : "rendered" }} · {{ store.result.events.length }} notes</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ store.result.info.slots.length }}</div>
              <div class="stat-label">sample slots used</div>
            </div>
            <div class="stat">
              <div class="stat-value" :class="{ 'text-bad': store.missingSlots.length || store.result.info.unmapped_notes }">{{ store.missingSlots.length + store.result.info.unmapped_notes }}</div>
              <div class="stat-label">silent: missing files / unmapped notes</div>
            </div>
          </div>
          <div class="msg msg-warn" v-if="store.result.info.limited">The mix was scaled down to avoid clipping (chords add up); relative levels are kept.</div>

          <div class="panel flex flex-col gap-2.5">
            <h3>Sample slots used</h3>
            <table class="table [&_th:first-child]:w-[72px] [&_td:first-child]:w-[72px] [&_th:nth-child(2)]:w-[72px] [&_td:nth-child(2)]:w-[72px]">
              <thead>
                <tr><th>Key zone</th><th>Layer</th><th>File</th><th class="num w-[60px]">Notes</th></tr>
              </thead>
              <tbody>
                <tr v-for="s in store.result.info.slots" :key="s.sample" :class="{ 'text-bad': s.error }">
                  <td class="tabular-nums">{{ noteName(s.zone_pitch) }}</td>
                  <td class="tabular-nums">{{ s.layer_velocity.toFixed(2) }}</td>
                  <td class="tabular-nums truncate" :title="s.error ?? s.sample">{{ s.sample }}<span v-if="s.error"> — {{ s.error }}</span></td>
                  <td class="num tabular-nums w-[60px]">{{ s.notes }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
