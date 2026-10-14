<script setup lang="ts">
import { Feather, FolderOpen } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import DropZone from "../components/DropZone.vue";
import { CUSTOM, useThinStore } from "../stores/thin";
import { formatBytes, noteName } from "../format";

const store = useThinStore();
onMounted(store.init);

async function pickParent() {
  const dir = await open({ directory: true, title: "Pick the folder that will hold the new multi-sample" });
  if (typeof dir === "string") store.parent = dir;
}

/** Rows of the preview grid: source layer indexes, loudest first (every zone has at most `maxLayers`). */
const maxLayers = computed(() => Math.max(0, ...(store.plan?.zones.map((z) => z.layers.length) ?? [0])));
const rows = computed(() => Array.from({ length: maxLayers.value }, (_, i) => maxLayers.value - 1 - i));

function cellClass(zi: number, li: number) {
  const z = store.plan?.zones[zi];
  const l = z?.layers[li];
  if (!l) return "none";
  return l.kept ? "kept" : z!.kept ? "dropped-layer" : "dropped-zone";
}
function cellTitle(zi: number, li: number) {
  const z = store.plan?.zones[zi];
  const l = z?.layers[li];
  if (!z || !l) return "";
  return `${z.note_name} · layer ${li + 1}, from velocity ${Math.round(l.velocity * 127)} · ${l.kept ? "kept" : "dropped"}`;
}
</script>

<template>
  <div class="screen">
    <div class="row">
      <div class="col" style="width: 340px; flex-shrink: 0">
        <div class="panel col">
          <h3>Source multi-sample</h3>
          <DropZone label=".elmulti" :extensions="['elmulti']" @file="store.load" />
          <div class="mono dim ellipsis" v-if="store.source" :title="store.source.path">{{ store.source.path }}</div>
          <div class="facts" v-if="store.source">
            <span class="dim">Key zones</span><span class="mono">{{ store.source.key_zones }} ({{ noteName(store.source.low) }} – {{ noteName(store.source.high) }}, step {{ store.source.step }})</span>
            <span class="dim">Velocity layers</span><span class="mono">{{ store.source.layers }}</span>
            <span class="dim">Samples</span><span class="mono">{{ store.source.sample_count }} · {{ formatBytes(store.source.bytes) }}</span>
          </div>
          <div class="msg warn" v-if="store.source && store.source.missing.length">
            {{ store.source.missing.length }} sample(s) missing next to the .elmulti; the reduction will fail if it needs one of them.
          </div>
        </div>

        <div class="panel col" v-if="store.source">
          <h3>Level</h3>
          <div class="dim">The Generate detail ladder, applied to this source. Levels finer than the source are greyed out.</div>
          <div class="levels">
            <button
              v-for="l in store.levels"
              :key="l.name"
              :class="{ primary: store.level === l.name }"
              :disabled="!store.reachable(l)"
              @click="store.selectLevel(l.name)"
            >
              <span>{{ l.name }}</span>
              <span class="dim mono">step {{ l.step }} · {{ l.layers }} layers</span>
            </button>
            <button :class="{ primary: store.level === CUSTOM }" @click="store.setCustom">
              <span>{{ CUSTOM }}</span>
              <span class="dim mono">your own numbers</span>
            </button>
          </div>
          <div class="field">
            <label>Key step</label>
            <span><input type="number" v-model.number="store.step" :min="1" :max="48" /><span class="unit">st</span></span>
          </div>
          <div class="field">
            <label>Velocity layers</label>
            <span><input type="number" v-model.number="store.layers" :min="1" :max="store.source.layers" /><span class="unit"></span></span>
          </div>
        </div>

        <div class="panel col" v-if="store.source">
          <h3>Output</h3>
          <div class="field">
            <label>Name</label>
            <input type="text" v-model="store.name" style="width: 190px" />
          </div>
          <div class="field">
            <label>Folder</label>
            <button @click="pickParent"><FolderOpen class="icon" />Choose…</button>
          </div>
          <div class="dim mono ellipsis" v-if="store.parent" :title="store.parent">{{ store.parent }}</div>
          <div class="dim">A new folder <span class="mono">{{ store.name.trim().replace(/\s+/g, "_") || "…" }}</span> is created there with the kept samples copied. The source is never modified.</div>
          <div class="actions">
            <button class="primary" :disabled="!store.plan || !store.parent || !store.name.trim() || store.running" @click="store.start">
              <Feather class="icon" />
              {{ store.running ? "Writing…" : "Write lighter multi-sample" }}
            </button>
          </div>
        </div>
      </div>

      <div class="col" style="flex: 1">
        <div class="msg err" v-if="store.error">{{ store.error }}</div>
        <div class="panel col" v-if="store.running">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="dim mono ellipsis" v-if="store.progress">Copying {{ store.progress.done }} / {{ store.progress.total }} · {{ store.progress.file }}</div>
        </div>
        <div class="msg ok" v-if="store.summary">
          Written: <span class="mono">{{ store.summary.elmulti_path }}</span> · {{ store.summary.key_zones }} key zones, {{ store.summary.sample_count }} samples, {{ formatBytes(store.summary.bytes) }}.
        </div>

        <template v-if="store.plan && store.source">
          <div class="stats">
            <div class="stat">
              <div class="value mono">{{ store.plan.key_zones }} <span class="dim">/ {{ store.source.key_zones }}</span></div>
              <div class="label">key zones kept</div>
            </div>
            <div class="stat">
              <div class="value mono">{{ store.plan.layers }} <span class="dim">/ {{ store.source.layers }}</span></div>
              <div class="label">velocity layers</div>
            </div>
            <div class="stat">
              <div class="value mono">{{ formatBytes(store.plan.bytes) }} <span class="dim">/ {{ formatBytes(store.source.bytes) }}</span></div>
              <div class="label">{{ store.plan.sample_count }} samples · {{ store.ratio ? store.ratio.toFixed(1) + "× smaller" : "" }}</div>
            </div>
          </div>

          <div class="panel col">
            <h3>What is kept</h3>
            <div class="grid-wrap">
              <table class="grid">
                <thead>
                  <tr>
                    <th></th>
                    <th v-for="z in store.plan.zones" :key="z.pitch" :class="{ dim: !z.kept }">{{ z.note_name }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="li in rows" :key="li">
                    <th class="mono">{{ li + 1 }}</th>
                    <td v-for="(z, zi) in store.plan.zones" :key="z.pitch" :class="cellClass(zi, li)" :title="cellTitle(zi, li)"></td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="legend dim">
              <span><i class="kept"></i> kept</span>
              <span><i class="dropped-layer"></i> layer merged into a neighbour</span>
              <span><i class="dropped-zone"></i> key zone dropped</span>
            </div>
            <div class="dim">
              Key zones: the source zone nearest to each ideal pitch (lowest + n × step) is kept, with its pitch and key center untouched.
              Velocity layers: the source layers are split into equal groups; each group keeps the threshold of its softest layer and the
              samples of its middle layer, so velocity ranges still cover 0–127 the same way. Loop points and trims travel with the samples.
            </div>
          </div>
        </template>
        <div class="dim" v-else-if="!store.error">Drop a heavy .elmulti to derive a lighter version of it.</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.facts { display: grid; grid-template-columns: auto 1fr; gap: 3px 16px; }
.levels { display: flex; flex-direction: column; gap: 4px; }
.levels button { display: flex; justify-content: space-between; gap: 10px; text-align: left; }
.levels button.primary .dim { color: inherit; opacity: 0.75; }
.grid-wrap { overflow: auto; }
.grid { border-collapse: separate; border-spacing: 2px; }
.grid th { font-weight: 500; color: var(--fg-dim); font-size: 11px; padding: 0 2px; text-align: center; }
.grid th.dim { opacity: 0.4; }
.grid td { width: 18px; height: 14px; border-radius: 3px; background: var(--bg-3); }
.grid td.none { background: transparent; }
td.kept, i.kept { background: var(--accent); }
td.dropped-layer, i.dropped-layer { background: var(--line); }
td.dropped-zone, i.dropped-zone { background: var(--bg-3); }
.legend { display: flex; gap: 16px; font-size: 12px; }
.legend i { display: inline-block; width: 10px; height: 10px; border-radius: 2px; margin-right: 5px; vertical-align: -1px; }
</style>
