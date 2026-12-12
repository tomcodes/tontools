<script setup lang="ts">
/** Edit's Normalize: the multi-sample opened brought to a target level, per velocity layer or whole, as a new
 *  multi-sample (opened in Edit after) or in place. */
import { FolderOpen, Gauge, LoaderCircle, Save, X } from "lucide-vue-next";
import { computed, onMounted, onUnmounted, watch } from "vue";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useNormalizeStore } from "../stores/normalize";
import { useEditStore } from "../stores/edit";
import { safeFileName } from "../format";

const emit = defineEmits<{ (e: "close"): void; (e: "save"): void }>();
const store = useNormalizeStore();
const edit = useEditStore();

/** Gains above this raise the noise floor as much: pointed out. */
const LOUD_GAIN_DB = 24;

onMounted(() => {
  store.summary = null;
  if (edit.path && !edit.dirty) void store.load(edit.path);
  window.addEventListener("keydown", onKey);
});
const onKey = (e: KeyboardEvent) => {
  if (e.key === "Escape" && !store.running) emit("close");
};
onUnmounted(() => window.removeEventListener("keydown", onKey));

// Once written, Edit goes on with the result (the new multi-sample, or the same one with its new levels).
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

async function start() {
  if (store.output === "in_place") {
    const ok = await ask(
      `${store.plan?.changed ?? 0} sample file(s) of ${store.source?.name} will be replaced. Projects that loaded this multi-sample play the same files and will sound different too. Back the card up first.`,
      { title: "Replace the samples?", kind: "warning", okLabel: "Replace", cancelLabel: "Cancel" },
    );
    if (!ok) return;
  }
  await store.start();
}

const fmt = (db: number | null | undefined, sign = false) =>
  db === null || db === undefined ? "–" : `${sign && db > 0 ? "+" : ""}${db.toFixed(1)} dB`;

const rows = computed(() => Array.from({ length: store.source?.layers ?? 0 }, (_, i) => (store.source?.layers ?? 0) - 1 - i));
const gains = computed(() => Object.values(store.plan?.file_gain_db ?? {}).filter((g): g is number => g !== null));
const minGain = computed(() => (gains.value.length ? Math.min(...gains.value) : null));
const maxGain = computed(() => (gains.value.length ? Math.max(...gains.value) : null));
const loudest = computed(() => {
  const p = (store.plan?.layer_peak_db ?? []).filter((v): v is number => v !== null);
  return p.length ? Math.max(...p) : null;
});
/** Every slot plays the same file (one long render, each slot a stretch of it): one gain whatever the mode. */
const oneFile = computed(() => !!store.source && store.source.samples.length === 1 && store.source.zones.some((z) => z.layers.length > 0));

const canStart = computed(
  () =>
    !!store.plan &&
    !store.running &&
    !store.measuring &&
    store.plan.unreadable.length === 0 &&
    store.plan.changed > 0 &&
    (store.output === "in_place" || (!!store.parent && !!store.name.trim())),
);
</script>

<template>
  <div class="fixed inset-0 bg-[rgb(0_0_0/.55)] flex items-center justify-center z-50" @click.self="!store.running && emit('close')">
    <div class="w-[620px] max-w-[calc(100vw-40px)] max-h-[calc(100vh-40px)] overflow-auto bg-bg-2 border border-line rounded-[10px] px-[22px] py-5 flex flex-col gap-4" role="dialog" aria-label="Normalize">
      <div class="flex items-center justify-between">
        <h2 class="m-0 text-xl tracking-[.04em]">Normalize</h2>
        <button class="bg-transparent border-none text-fg-dim hover:bg-transparent hover:text-fg" :disabled="store.running" @click="emit('close')" aria-label="Close"><X class="icon" /></button>
      </div>

      <template v-if="edit.dirty">
        <div class="msg msg-warn">Normalize works on the files as saved: save your changes first.</div>
        <div><button class="primary" @click="emit('save')"><Save class="icon" />Save as…</button></div>
      </template>

      <template v-else>
        <div class="flex flex-col gap-1">
          <button class="justify-start text-left flex-col items-start" :class="{ primary: store.mode === 'per_layer' }" @click="store.mode = 'per_layer'">
            <span>Per velocity layer</span>
            <span class="text-fg-dim text-[12px] font-normal">The loudest note of each layer reaches the target. Notes keep their levels within a layer; soft layers come up to the loud ones.</span>
          </button>
          <button class="justify-start text-left flex-col items-start" :class="{ primary: store.mode === 'whole' }" @click="store.mode = 'whole'">
            <span>Whole multi-sample</span>
            <span class="text-fg-dim text-[12px] font-normal">One gain for everything: the loudest sample reaches the target, every level difference is kept.</span>
          </button>
        </div>
        <div class="field">
          <label>Loudest peak at</label>
          <span><input type="number" class="w-[70px]" v-model.number="store.targetDb" :max="0" :min="-24" step="0.1" /><span class="unit">dB</span></span>
        </div>

        <template v-if="store.measuring">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.progress">Measuring {{ store.progress.done }} / {{ store.progress.total }} · {{ store.progress.file }}</div>
        </template>

        <template v-else-if="store.plan && store.source">
          <div class="msg msg-err" v-if="store.plan.unreadable.length">
            {{ store.plan.unreadable.length }} sample(s) cannot be read, nothing can be written: {{ store.plan.unreadable.slice(0, 5).join(", ") }}<template v-if="store.plan.unreadable.length > 5">…</template>
          </div>
          <div class="msg msg-warn" v-if="loudest !== null && loudest > 0">
            Peaks up to {{ fmt(loudest, true) }}FS, above full scale: a float file keeps them, the Tonverk will likely clip them. Normalize brings them down.
          </div>
          <div class="msg" v-if="oneFile">All the notes share one file: one gain for the whole multi-sample, whatever the mode.</div>
          <div class="msg msg-warn" v-else-if="store.plan.shared.length">
            {{ store.plan.shared.length }} sample(s) are played by several velocity layers: each takes the smallest of their gains, so it never clips.
          </div>
          <div class="msg msg-warn" v-if="maxGain !== null && maxGain > LOUD_GAIN_DB">
            Up to {{ fmt(maxGain, true) }}: the background noise of the quietest samples comes up as much.
          </div>
          <div class="msg" v-if="store.plan.changed === 0 && !store.plan.unreadable.length">Already there: no sample needs more than 0.1 dB.</div>

          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]">
            <span class="text-fg-dim">Loudest peak now</span><span class="tabular-nums">{{ fmt(loudest, true) }}</span>
            <span class="text-fg-dim">Gain</span>
            <span class="tabular-nums">{{ fmt(minGain, true) }}<template v-if="maxGain !== null && maxGain !== minGain"> … {{ fmt(maxGain, true) }}</template></span>
            <span class="text-fg-dim">Samples changed</span><span class="tabular-nums">{{ store.plan.changed }} / {{ store.source.samples.length }}</span>
          </div>
          <table class="table max-w-[420px]" v-if="store.mode === 'per_layer' && !oneFile && rows.length > 1">
            <thead>
              <tr><th>Velocity layer</th><th class="num">Loudest peak</th><th class="num">Gain</th></tr>
            </thead>
            <tbody>
              <tr v-for="li in rows" :key="li">
                <td class="tabular-nums">{{ li + 1 }}</td>
                <td class="num">{{ fmt(store.plan.layer_peak_db[li]) }}</td>
                <td class="num">{{ fmt(store.plan.layer_gain_db[li], true) }}</td>
              </tr>
            </tbody>
          </table>
        </template>

        <div class="flex flex-col gap-2 border border-line rounded-lg p-3" v-if="store.source">
          <div class="flex gap-1">
            <button class="flex-1" :class="{ primary: store.output === 'new_folder' }" @click="store.output = 'new_folder'">A new multi-sample</button>
            <button class="flex-1" :class="{ primary: store.output === 'in_place' }" @click="store.output = 'in_place'">Replace the samples</button>
          </div>
          <template v-if="store.output === 'new_folder'">
            <div class="flex items-center gap-2">
              <input type="text" class="flex-1" v-model="store.name" aria-label="New multi-sample name" />
              <button @click="pickParent"><FolderOpen class="icon" />Folder…</button>
            </div>
            <div class="text-fg-dim text-[12px] [overflow-wrap:anywhere]">
              A new folder {{ safeFileName(store.name) || "…" }} in {{ store.parent }}, with every sample. The one opened stays as it is, and
              the editor goes on with the new one. Peaks are measured on whole files, trims included, so nothing clips; loops and trims stay where they are.
            </div>
          </template>
          <div class="text-fg-dim text-[12px]" v-else>
            The sample files are replaced. Projects that loaded this multi-sample play the same files: they will sound different too.
          </div>
        </div>

        <template v-if="store.running">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.progress">{{ store.progress.phase }} {{ store.progress.done }} / {{ store.progress.total }} · {{ store.progress.file }}</div>
        </template>
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

        <div class="flex justify-end gap-2">
          <button :disabled="store.running" @click="emit('close')">Cancel</button>
          <button class="primary" :disabled="!canStart" @click="start">
            <LoaderCircle v-if="store.running" class="icon animate-spin" /><Gauge v-else class="icon" />
            {{ store.output === "in_place" ? "Normalize in place" : "Write normalized copy" }}
          </button>
        </div>
      </template>
    </div>
  </div>
</template>
