<script setup lang="ts">
import { Download, FileMusic, FolderOpen, Play, RotateCcw, Square } from "lucide-vue-next";
import { computed, onMounted, onUnmounted } from "vue";
import { open, save } from "@tauri-apps/plugin-dialog";
import { usePreviewStore } from "../stores/preview";
import { formatDuration, noteName } from "../format";

const store = usePreviewStore();
onMounted(store.init);
onUnmounted(store.pause);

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
  <div class="screen">
    <div class="row">
      <div class="col" style="width: 360px; flex-shrink: 0">
        <div class="panel col">
          <h3>Multi-samples</h3>
          <div v-if="store.cards.length" class="col" style="gap: 6px">
            <button v-for="c in store.cards" :key="c.root" :class="{ primary: store.folder?.startsWith(c.user_dir) }" @click="store.setFolder(c.user_dir + '/Multi-sampled Instruments')" style="text-align: left">
              {{ c.label }} <span class="dim mono">Multi-sampled Instruments</span>
            </button>
          </div>
          <div class="actions">
            <button @click="pickFolder"><FolderOpen class="icon" />Folder…</button>
            <button @click="pickFile"><FileMusic class="icon" />Open .elmulti…</button>
          </div>
          <input v-model="store.filter" placeholder="Filter" v-if="store.multis.length > 8" />
          <div class="multis" v-if="store.visibleMultis.length">
            <button v-for="m in store.visibleMultis" :key="m.path" :class="{ primary: store.selected === m.path }" @click="store.select(m.path)" :title="m.path">
              <span class="ellipsis" style="flex: 1">{{ m.name }}</span>
              <span class="dim mono" v-if="m.key_zones">{{ m.key_zones }} zones</span>
            </button>
          </div>
          <div class="dim" v-else-if="store.folder">No .elmulti found in this folder.</div>
          <div class="dim" v-else>Pick the card, a folder, or one .elmulti file.</div>
        </div>
      </div>

      <div class="col" style="flex: 1">
        <div class="panel col">
          <h3>Sequence</h3>
          <div class="templates">
            <button v-for="t in store.templates" :key="t.id" :class="{ primary: store.template === t.id }" @click="store.setTemplate(t.id)">{{ t.title }}</button>
          </div>
          <div class="dim" v-if="currentTemplate">{{ currentTemplate.description }}</div>
          <div class="row" style="gap: 16px; align-items: center">
            <label class="field">BPM <input type="number" v-model.number="store.bpm" min="20" max="400" step="1" style="width: 70px" /></label>
            <label class="field">Release <input type="number" v-model.number="store.releaseSecs" min="0.01" max="5" step="0.1" style="width: 70px" /> s</label>
            <label class="check"><input type="checkbox" v-model="store.looped" /> Loop until Stop</label>
          </div>
          <div class="actions">
            <button class="primary" :disabled="!store.selected || store.rendering" @click="store.play(false)">
              <Play class="icon" />
              {{ store.rendering ? "Rendering…" : "Render & play" }}
            </button>
            <button :disabled="!store.result" @click="store.replay()"><RotateCcw class="icon" />Play again</button>
            <button :disabled="!store.result" @click="store.stop()"><Square class="icon" />Stop</button>
            <button :disabled="!store.result" @click="exportWav"><Download class="icon" />Export WAV…</button>
          </div>
          <div class="dim">
            Raw samples, no filter or effect. Notes go to the nearest key zone and the highest velocity layer under their
            velocity; loops and trims from the .elmulti are honoured. While playing, pick another multi-sample or sequence
            to switch at the same position: renders are kept in memory for the session, so a second switch is instant.
          </div>
        </div>

        <div class="panel col" v-if="roll">
          <h3>
            Notes · {{ roll.count }} · {{ formatDuration(roll.secs) }} at {{ store.bpm }} BPM
            <template v-if="store.sequence"> · multi-sample covers {{ noteName(store.sequence.low) }} – {{ noteName(store.sequence.high) }}</template>
          </h3>
          <svg
            class="roll"
            :class="{ seekable: store.result }"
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
              <rect class="played" x="0" y="0" :width="playhead.x" :height="roll.height" />
              <line class="playhead" :x1="playhead.x" :x2="playhead.x" y1="0" :y2="roll.height" vector-effect="non-scaling-stroke" />
            </template>
          </svg>
          <div class="progress" :title="playhead ? formatDuration(playhead.secs) : store.result ? 'click the notes above to move the playhead' : 'not playing'">
            <div class="bar" :style="{ width: (playhead?.x ?? 0) + '%', transition: 'none' }"></div>
          </div>
          <div class="dim mono roll-foot">
            <span>{{ noteName(roll.lo) }} – {{ noteName(roll.hi) }}</span>
            <span class="legend">
              velocity
              <span v-for="v in legend" :key="v" class="swatch" :style="{ background: velocityColor(v) }" :title="`velocity ${v}`"></span>
              <span>8 → 127</span>
            </span>
            <span v-if="playhead">{{ formatDuration(playhead.secs) }} / {{ formatDuration(roll.secs) }}</span>
            <span v-else>{{ roll.end.toFixed(0) }} beats</span>
          </div>
        </div>

        <div class="msg err" v-if="store.error">{{ store.error }}</div>
        <div class="panel col" v-if="store.rendering">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="dim mono">
            <template v-if="store.progress">{{ store.progress.phase }}: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template>
            <template v-else>Starting…</template>
          </div>
        </div>

        <template v-if="store.result">
          <div class="stats">
            <div class="stat">
              <div class="value mono">{{ formatDuration(store.result.info.duration_secs) }}</div>
              <div class="label">{{ store.result.cached ? "from cache" : "rendered" }} · {{ store.result.events.length }} notes</div>
            </div>
            <div class="stat">
              <div class="value mono">{{ store.result.info.slots.length }}</div>
              <div class="label">sample slots used</div>
            </div>
            <div class="stat" :class="{ bad: store.missingSlots.length || store.result.info.unmapped_notes }">
              <div class="value mono">{{ store.missingSlots.length + store.result.info.unmapped_notes }}</div>
              <div class="label">silent: missing files / unmapped notes</div>
            </div>
          </div>
          <div class="msg warn" v-if="store.result.info.limited">The mix was scaled down to avoid clipping (chords add up); relative levels are kept.</div>

          <div class="panel col">
            <h3>Sample slots used</h3>
            <table class="table">
              <thead>
                <tr><th>Key zone</th><th>Layer</th><th>File</th><th class="num">Notes</th></tr>
              </thead>
              <tbody>
                <tr v-for="s in store.result.info.slots" :key="s.sample" :class="{ missing: s.error }">
                  <td class="mono">{{ noteName(s.zone_pitch) }}</td>
                  <td class="mono">{{ s.layer_velocity.toFixed(2) }}</td>
                  <td class="mono ellipsis" :title="s.error ?? s.sample">{{ s.sample }}<span v-if="s.error"> — {{ s.error }}</span></td>
                  <td class="num mono">{{ s.notes }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.multis { display: flex; flex-direction: column; gap: 4px; max-height: 60vh; overflow: auto; }
.multis button { display: flex; gap: 8px; align-items: center; text-align: left; }
.templates { display: flex; gap: 6px; flex-wrap: wrap; }
.field { display: flex; gap: 6px; align-items: center; }
.stat.bad .value { color: var(--bad); }
.roll { width: 100%; height: 180px; background: var(--bg-3); border-radius: 4px; }
.roll.seekable { cursor: col-resize; }
.roll .played { fill: var(--fg); opacity: 0.06; }
.roll .playhead { stroke: var(--fg); stroke-width: 1.5px; opacity: 0.9; }
.roll-foot { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
.legend { display: inline-flex; align-items: center; gap: 4px; }
.swatch { display: inline-block; width: 14px; height: 10px; border-radius: 2px; }
.table { width: 100%; border-collapse: collapse; font-size: 12px; table-layout: fixed; }
.table th { text-align: left; color: var(--fg-dim); font-weight: 500; padding: 4px 6px; border-bottom: 1px solid var(--line); }
.table td { padding: 3px 6px; border-bottom: 1px solid var(--bg-3); }
.table th:first-child, .table td:first-child, .table th:nth-child(2), .table td:nth-child(2) { width: 72px; }
.table .num { text-align: right; width: 60px; }
.table tr.missing td { color: var(--bad); }
</style>
