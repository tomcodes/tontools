<script setup lang="ts">
/** Share Projects: a zip of a few projects and the files they use, to put on another card. */
import { FileArchive, FolderSearch, LoaderCircle, RefreshCw, TriangleAlert, X } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useShareStore } from "../stores/share";
import NoCard from "../components/NoCard.vue";
import { formatBytes } from "../format";
import type { ShareProject } from "../types";

const store = useShareStore();
onMounted(store.detect);

/** Rows of the file list at most. */
const SHOWN = 400;

const userBytes = (p: ShareProject) => p.files.filter((f) => !f.factory).reduce((n, f) => n + f.bytes, 0);
const factoryCount = (p: ShareProject) => p.files.filter((f) => f.factory).length;
const activePicked = computed(() => store.chosen.filter((p) => p.active));
/** The files of the zip as listed: those that go in, the factory ones flagged when left out. */
const listed = computed(() => [...store.files].sort((a, b) => Number(a.factory) - Number(b.factory) || a.path.localeCompare(b.path)));

/** A zip name from the projects picked, safe on every system. */
function defaultName(): string {
  const names = store.chosen.map((p) => p.name);
  const base = names.length === 1 ? names[0] : `${names.length} Tonverk projects`;
  return `${base.replace(/[\\/:*?"<>|]+/g, "_").trim() || "Tonverk projects"}.zip`;
}

async function pickAndWrite() {
  const dest = await save({ title: "Save the zip", defaultPath: defaultName(), filters: [{ name: "Zip", extensions: ["zip"] }] });
  if (typeof dest === "string") await store.write(dest.toLowerCase().endsWith(".zip") ? dest : `${dest}.zip`);
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-[420px] shrink-0">
        <NoCard v-if="!store.card" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <h3>Share Projects</h3>
          <div class="text-fg-dim">
            A zip of the projects you pick and the samples, wavetables and multi-samples they use, laid out as on the card. Whoever gets it
            copies its content to the root of their card and opens the projects there. Nothing on your card changes.
          </div>
          <div class="flex items-center gap-2">
            <div class="text-fg-dim flex-1" v-if="store.loading && !store.plan"><LoaderCircle class="icon animate-spin" />Reading the projects…</div>
            <div class="flex-1" v-else></div>
            <button :disabled="store.loading || store.writing" @click="store.load(true)"><RefreshCw class="icon" />Refresh</button>
          </div>
          <div class="text-fg-dim" v-if="store.plan && !store.plan.projects.length">No project on this card.</div>
          <div class="flex flex-col gap-1" v-if="store.plan?.projects.length">
            <label
              v-for="p in store.plan.projects"
              :key="p.name"
              class="flex items-start gap-2.5 px-2.5 py-2 rounded-md border border-line"
              :class="p.error ? 'opacity-60' : 'cursor-pointer hover:bg-bg-3'"
              :data-cy="`share-project-${p.name}`"
            >
              <input type="checkbox" class="mt-[3px]" :disabled="!!p.error || store.writing" :checked="store.picked.has(p.name)" @change="store.toggle(p.name)" />
              <span class="flex flex-col min-w-0 flex-1">
                <span class="flex items-center gap-2">
                  <span class="truncate font-medium">{{ p.name }}</span>
                  <span class="text-[11px] text-warn border border-warn rounded px-1" v-if="p.active">loaded on the Tonverk</span>
                </span>
                <span class="text-[12px] text-bad" v-if="p.error">{{ p.error }}</span>
                <span class="text-[12px] text-fg-dim tabular-nums" v-else>
                  {{ formatBytes(p.project_bytes + userBytes(p)) }} · {{ p.files.length - factoryCount(p) }} file(s)<template v-if="factoryCount(p)"> · {{ factoryCount(p) }} factory</template><template v-if="p.missing.length"> · <span class="text-warn">{{ p.missing.length }} missing</span></template>
                </span>
              </span>
            </label>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="panel flex flex-col gap-2.5" v-if="store.card">
          <h3>The zip</h3>
          <div class="text-fg-dim" v-if="!store.chosen.length">Pick one or more projects.</div>
          <template v-else>
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
              <span class="text-fg-dim">Projects</span><span>{{ store.chosen.length }}</span>
              <span class="text-fg-dim">Files they use</span>
              <span>{{ store.files.length - (store.includeFactory ? 0 : store.factoryFiles.length) }}<template v-if="!store.includeFactory && store.factoryFiles.length"> (and {{ store.factoryFiles.length }} factory file(s) left out)</template></span>
              <span class="text-fg-dim">Size</span><span>about {{ formatBytes(store.bytes) }}</span>
            </div>
            <label class="flex items-start gap-2 cursor-pointer" v-if="store.factoryFiles.length">
              <input type="checkbox" class="mt-[3px]" v-model="store.includeFactory" :disabled="store.writing" data-cy="share-include-factory" />
              <span>
                Include the factory files
                <span class="block text-fg-dim text-[12px]">They come with every Tonverk, so they are left out by default and listed in the zip's README. Include them when the other card may run an older firmware or had its factory library removed.</span>
              </span>
            </label>
            <div class="msg msg-warn flex gap-2" v-if="activePicked.length">
              <TriangleAlert class="icon shrink-0 mt-0.5" />
              <span>{{ activePicked.map((p) => p.name).join(", ") }} {{ activePicked.length > 1 ? "are" : "is" }} loaded on the Tonverk: its latest changes may be only in the device's working copy. Save the project on the Tonverk first, then put the card back.</span>
            </div>
            <div class="msg msg-warn" v-if="store.missing.length">
              {{ store.missing.length }} file(s) these projects use are not on the card: they will be silent on the other card too, and are listed in the zip's README.
            </div>
            <div class="text-fg-dim text-[12px]">
              On the other card, a project or a file with the same name is replaced. The README in the zip says how to install it.
            </div>
            <div class="flex gap-2.5 items-center">
              <button class="primary" :disabled="!store.canWrite" @click="pickAndWrite" data-cy="share-write"><FileArchive class="icon" />Save the zip…</button>
              <button v-if="store.writing" @click="store.cancel"><X class="icon" />Cancel</button>
            </div>
            <template v-if="store.writing">
              <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
              <div class="text-fg-dim tabular-nums truncate" v-if="store.progress">
                {{ formatBytes(store.progress.done) }} / {{ formatBytes(store.progress.total) }} · {{ store.progress.file }}
              </div>
            </template>
          </template>
          <div class="msg msg-ok flex flex-col gap-2" v-if="store.result && !store.writing">
            <span>
              {{ store.result.zip.split(/[\\/]/).pop() }} written: {{ store.result.projects.length }} project(s), {{ store.result.files }} file(s),
              {{ formatBytes(store.result.zip_bytes) }}.<template v-if="store.result.factory_left_out"> {{ store.result.factory_left_out }} factory file(s) left out.</template><template v-if="store.result.missing"> {{ store.result.missing }} missing file(s) listed in the README.</template>
            </span>
            <div><button @click="revealItemInDir(store.result.zip)"><FolderSearch class="icon" />Show the file</button></div>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.chosen.length">
          <h3>Files they use</h3>
          <div class="list-box max-h-[60vh] tabular-nums" v-if="listed.length">
            <div v-for="f in listed.slice(0, SHOWN)" :key="f.path" class="grid grid-cols-[minmax(0,1fr)_auto_auto] gap-3" :class="f.factory && !store.includeFactory ? 'text-fg-dim' : ''" :title="f.path">
              <span class="truncate">{{ f.path }}</span>
              <span class="text-fg-dim">{{ f.factory ? (store.includeFactory ? "factory" : "factory, left out") : f.kind === "multi_sample" ? "multi-sample" : f.kind }}</span>
              <span class="text-fg-dim text-right w-20">{{ formatBytes(f.bytes) }}</span>
            </div>
            <div class="text-fg-dim" v-if="listed.length > SHOWN">… and {{ listed.length - SHOWN }} more</div>
          </div>
          <div class="text-fg-dim" v-else>Only the project folders: they use no file of the card.</div>
          <template v-if="store.missing.length">
            <div class="text-fg-dim text-[12px] mt-1">Not on the card:</div>
            <div class="list-box max-h-[20vh]">
              <div v-for="m in store.missing" :key="m" class="truncate text-warn" :title="m">{{ m }}</div>
            </div>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>
