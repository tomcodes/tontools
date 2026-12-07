<script setup lang="ts">
/** Edit's "Save a lighter copy": Thin Out on the multi-sample opened, a new multi-sample with fewer key zones and
 *  velocity layers (samples copied, no re-render), opened in Edit after. */
import { Feather, FolderOpen, LoaderCircle, Save, X } from "lucide-vue-next";
import { computed, onMounted, onUnmounted, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { CUSTOM, useThinStore } from "../stores/thin";
import { useEditStore } from "../stores/edit";
import { formatBytes } from "../format";

const emit = defineEmits<{ (e: "close"): void; (e: "save"): void }>();
const store = useThinStore();
const edit = useEditStore();

onMounted(async () => {
  window.addEventListener("keydown", onKey);
  store.summary = null;
  await store.init();
  if (edit.path && !edit.dirty) await store.load(edit.path);
});
const onKey = (e: KeyboardEvent) => {
  if (e.key === "Escape" && !store.running) emit("close");
};
onUnmounted(() => window.removeEventListener("keydown", onKey));

watch(
  () => store.summary,
  async (s) => {
    if (!s) return;
    await edit.load(s.elmulti_path);
    emit("close");
  },
);

async function pickParent() {
  const dir = await open({ directory: true, title: "Pick the folder that will hold the new multi-sample" });
  if (typeof dir === "string") store.parent = dir;
}

/** Rows of the preview grid: source layer indexes, loudest first. */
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
</script>

<template>
  <div class="fixed inset-0 bg-[rgb(0_0_0/.55)] flex items-center justify-center z-50" @click.self="!store.running && emit('close')">
    <div class="w-[660px] max-w-[calc(100vw-40px)] max-h-[calc(100vh-40px)] overflow-auto bg-bg-2 border border-line rounded-[10px] px-[22px] py-5 flex flex-col gap-4" role="dialog" aria-label="Save a lighter copy">
      <div class="flex items-center justify-between">
        <h2 class="m-0 text-xl tracking-[.04em]">Save a lighter copy</h2>
        <button class="bg-transparent border-none text-fg-dim hover:bg-transparent hover:text-fg" :disabled="store.running" @click="emit('close')" aria-label="Close"><X class="icon" /></button>
      </div>

      <template v-if="edit.dirty">
        <div class="msg msg-warn">The lighter copy is made from the file as saved: save your changes first.</div>
        <div><button class="primary" @click="emit('save')"><Save class="icon" />Save as…</button></div>
      </template>

      <template v-else-if="store.source">
        <div class="text-fg-dim text-[12px]">
          Fewer key zones and velocity layers, without rendering again: the samples kept are copied, loops and trims with them.
          {{ store.source.missing.length ? `${store.source.missing.length} sample(s) are missing next to the .elmulti: the copy fails if it needs one of them.` : "" }}
        </div>
        <div class="flex gap-4">
          <div class="flex flex-col gap-1 w-[230px] shrink-0">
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
            <div class="field mt-1">
              <label>Key step</label>
              <span><input type="number" class="w-[60px]" v-model.number="store.step" :min="1" :max="48" /><span class="unit">st</span></span>
            </div>
            <div class="field">
              <label>Velocity layers</label>
              <span><input type="number" class="w-[60px]" v-model.number="store.layers" :min="1" :max="store.source.layers" /><span class="unit"></span></span>
            </div>
          </div>

          <div class="flex flex-col gap-2.5 min-w-0 flex-1" v-if="store.plan">
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]">
              <span class="text-fg-dim">Key zones</span><span class="tabular-nums">{{ store.plan.key_zones }} / {{ store.source.key_zones }}</span>
              <span class="text-fg-dim">Velocity layers</span><span class="tabular-nums">{{ store.plan.layers }} / {{ store.source.layers }}</span>
              <span class="text-fg-dim">Size</span>
              <span class="tabular-nums">{{ formatBytes(store.plan.bytes) }} / {{ formatBytes(store.source.bytes) }}<template v-if="store.ratio"> · {{ store.ratio.toFixed(1) }}× smaller</template></span>
            </div>
            <div class="overflow-auto">
              <table class="border-separate border-spacing-0.5">
                <tbody>
                  <tr v-for="li in rows" :key="li">
                    <th class="font-medium text-fg-dim text-[11px] px-0.5 text-center tabular-nums">{{ li + 1 }}</th>
                    <td v-for="(z, zi) in store.plan.zones" :key="z.pitch" class="w-2.5 h-3 rounded-[2px]" :class="CELL_CLASS[cellKind(zi, li)]"></td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="flex gap-3 flex-wrap text-xs text-fg-dim">
              <span><i class="inline-block w-2.5 h-2.5 rounded-sm mr-[5px] align-[-1px] bg-accent"></i> kept</span>
              <span><i class="inline-block w-2.5 h-2.5 rounded-sm mr-[5px] align-[-1px] bg-line"></i> layer merged</span>
              <span><i class="inline-block w-2.5 h-2.5 rounded-sm mr-[5px] align-[-1px] bg-bg-3"></i> key zone dropped</span>
            </div>
          </div>
        </div>

        <div class="flex flex-col gap-2 border border-line rounded-lg p-3">
          <div class="flex items-center gap-2">
            <input type="text" class="flex-1" v-model="store.name" aria-label="New multi-sample name" />
            <button @click="pickParent"><FolderOpen class="icon" />Folder…</button>
          </div>
          <div class="text-fg-dim text-[12px] [overflow-wrap:anywhere]">
            A new folder {{ store.name.trim().replace(/\s+/g, "_") || "…" }} in {{ store.parent }}. The one opened stays as it is, and the editor goes on with the new one.
          </div>
        </div>

        <template v-if="store.running">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.progress">Copying {{ store.progress.done }} / {{ store.progress.total }} · {{ store.progress.file }}</div>
        </template>
      </template>
      <div class="text-fg-dim flex items-center gap-2" v-else-if="!store.error"><LoaderCircle class="icon animate-spin" />Reading the multi-sample…</div>
      <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

      <div class="flex justify-end gap-2" v-if="!edit.dirty">
        <button :disabled="store.running" @click="emit('close')">Cancel</button>
        <button class="primary" :disabled="!store.plan || !store.parent || !store.name.trim() || store.running" @click="store.start">
          <LoaderCircle v-if="store.running" class="icon animate-spin" /><Feather v-else class="icon" />Write lighter copy
        </button>
      </div>
    </div>
  </div>
</template>
