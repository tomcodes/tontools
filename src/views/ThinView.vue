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

type CellKind = "kept" | "dropped-layer" | "dropped-zone" | "none";
const CELL_CLASS: Record<CellKind, string> = { kept: "bg-accent", "dropped-layer": "bg-line", "dropped-zone": "bg-bg-3", none: "bg-transparent" };

function cellKind(zi: number, li: number): CellKind {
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
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-85 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>Source multi-sample</h3>
          <DropZone label=".elmulti" :extensions="['elmulti']" @file="store.load" />
          <div class="tabular-nums text-fg-dim truncate" v-if="store.source" :title="store.source.path">{{ store.source.path }}</div>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]" v-if="store.source">
            <span class="text-fg-dim">Key zones</span><span class="tabular-nums">{{ store.source.key_zones }} ({{ noteName(store.source.low) }} – {{ noteName(store.source.high) }}, step {{ store.source.step }})</span>
            <span class="text-fg-dim">Velocity layers</span><span class="tabular-nums">{{ store.source.layers }}</span>
            <span class="text-fg-dim">Samples</span><span class="tabular-nums">{{ store.source.sample_count }} · {{ formatBytes(store.source.bytes) }}</span>
          </div>
          <div class="msg msg-warn" v-if="store.source && store.source.missing.length">
            {{ store.source.missing.length }} sample(s) missing next to the .elmulti; the reduction will fail if it needs one of them.
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.source">
          <h3>Level</h3>
          <div class="text-fg-dim">The Generate detail ladder, applied to this source. Levels finer than the source are greyed out.</div>
          <div class="flex flex-col gap-1">
            <button
              v-for="l in store.levels"
              :key="l.name"
              class="justify-between text-left"
              :class="{ primary: store.level === l.name }"
              :disabled="!store.reachable(l)"
              @click="store.selectLevel(l.name)"
            >
              <span>{{ l.name }}</span>
              <span class="tabular-nums" :class="store.level === l.name ? 'opacity-75' : 'text-fg-dim'">step {{ l.step }} · {{ l.layers }} layers</span>
            </button>
            <button class="justify-between text-left" :class="{ primary: store.level === CUSTOM }" @click="store.setCustom">
              <span>{{ CUSTOM }}</span>
              <span :class="store.level === CUSTOM ? 'opacity-75' : 'text-fg-dim'">your own numbers</span>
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

        <div class="panel flex flex-col gap-2.5" v-if="store.source">
          <h3>Output</h3>
          <div class="field">
            <label>Name</label>
            <input type="text" class="w-[190px]" v-model="store.name" />
          </div>
          <div class="field">
            <label>Folder</label>
            <button @click="pickParent"><FolderOpen class="icon" />Choose…</button>
          </div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.parent" :title="store.parent">{{ store.parent }}</div>
          <div class="text-fg-dim">A new folder <span class="tabular-nums">{{ store.name.trim().replace(/\s+/g, "_") || "…" }}</span> is created there with the kept samples copied. The source is never modified.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.plan || !store.parent || !store.name.trim() || store.running" @click="store.start">
              <Feather class="icon" />
              {{ store.running ? "Writing…" : "Write lighter multi-sample" }}
            </button>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="panel flex flex-col gap-2.5" v-if="store.running">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.progress">Copying {{ store.progress.done }} / {{ store.progress.total }} · {{ store.progress.file }}</div>
        </div>
        <div class="msg msg-ok" v-if="store.summary">
          Written: <span class="tabular-nums">{{ store.summary.elmulti_path }}</span> · {{ store.summary.key_zones }} key zones, {{ store.summary.sample_count }} samples, {{ formatBytes(store.summary.bytes) }}.
        </div>

        <template v-if="store.plan && store.source">
          <div class="grid grid-cols-3 gap-3">
            <div class="stat">
              <div class="stat-value">{{ store.plan.key_zones }} <span class="text-fg-dim">/ {{ store.source.key_zones }}</span></div>
              <div class="stat-label">key zones kept</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ store.plan.layers }} <span class="text-fg-dim">/ {{ store.source.layers }}</span></div>
              <div class="stat-label">velocity layers</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ formatBytes(store.plan.bytes) }} <span class="text-fg-dim">/ {{ formatBytes(store.source.bytes) }}</span></div>
              <div class="stat-label">{{ store.plan.sample_count }} samples · {{ store.ratio ? store.ratio.toFixed(1) + "× smaller" : "" }}</div>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>What is kept</h3>
            <div class="overflow-auto">
              <table class="border-separate border-spacing-0.5">
                <thead>
                  <tr>
                    <th></th>
                    <th v-for="z in store.plan.zones" :key="z.pitch" class="font-medium text-fg-dim text-[11px] px-0.5 text-center" :class="{ 'opacity-40': !z.kept }">{{ z.note_name }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="li in rows" :key="li">
                    <th class="font-medium text-fg-dim text-[11px] px-0.5 text-center tabular-nums">{{ li + 1 }}</th>
                    <td v-for="(z, zi) in store.plan.zones" :key="z.pitch" class="w-[18px] h-3.5 rounded-[3px]" :class="CELL_CLASS[cellKind(zi, li)]" :title="cellTitle(zi, li)"></td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="flex gap-4 text-xs text-fg-dim">
              <span><i class="inline-block w-2.5 h-2.5 rounded-sm mr-[5px] align-[-1px] bg-accent"></i> kept</span>
              <span><i class="inline-block w-2.5 h-2.5 rounded-sm mr-[5px] align-[-1px] bg-line"></i> layer merged into a neighbour</span>
              <span><i class="inline-block w-2.5 h-2.5 rounded-sm mr-[5px] align-[-1px] bg-bg-3"></i> key zone dropped</span>
            </div>
            <div class="text-fg-dim">
              Key zones: the source zone nearest to each ideal pitch (lowest + n × step) is kept, with its pitch and key center untouched.
              Velocity layers: the source layers are split into equal groups; each group keeps the threshold of its softest layer and the
              samples of its middle layer, so velocity ranges still cover 0–127 the same way. Loop points and trims travel with the samples.
            </div>
          </div>
        </template>
        <div class="text-fg-dim" v-else-if="!store.error">Drop a heavy .elmulti to derive a lighter version of it.</div>
      </div>
    </div>
  </div>
</template>
