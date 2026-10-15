<script setup lang="ts">
import { ChartPie, FolderOpen, LoaderCircle, RefreshCw } from "lucide-vue-next";
import { computed, onMounted, reactive, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { CATEGORY_COLOR, CATEGORY_LABEL, useStorageStore } from "../stores/storage";
import Treemap from "../components/Treemap.vue";
import StorageTree from "../components/StorageTree.vue";
import { formatBytes } from "../format";

const store = useStorageStore();
onMounted(store.detect);

async function pickRoot() {
  const dir = await open({ directory: true, title: "Folder to report on" });
  if (typeof dir === "string") store.setRoot(dir);
}

const percent = (bytes: number) => {
  const total = store.report?.total_bytes ?? 0;
  return total ? `${((bytes / total) * 100).toFixed(1)}%` : "";
};

/** What the status line shows: the hovered node, else the folder currently displayed. */
const focus = computed(() => store.hovered ?? store.current);

/** Folders unfolded in the ncdu-style listing (`rel` paths); reset by a new scan. */
const expanded = reactive(new Set<string>());
watch(() => store.report, () => expanded.clear());
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5 flex flex-col">
    <div class="flex gap-5 items-start flex-1 min-h-0">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>Folder</h3>
          <div class="text-fg-dim">Pick the SD card's User folder, or any folder on disk. The scan starts right away.</div>
          <div v-if="store.cards.length" class="flex flex-col gap-1.5">
            <button
              v-for="c in store.cards"
              :key="c.root"
              class="justify-start text-left"
              :class="{ primary: store.root === c.user_dir }"
              @click="store.setRoot(c.user_dir)"
            >
              {{ c.label }} <span class="text-fg-dim tabular-nums">{{ c.user_dir }}</span>
            </button>
          </div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button @click="store.detect()"><RefreshCw class="icon" />Refresh</button>
            <button @click="pickRoot"><FolderOpen class="icon" />Choose folder…</button>
          </div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.root" :title="store.root">{{ store.root }}</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.root || store.scanning" @click="store.scan()">
              <ChartPie class="icon" />
              {{ store.scanning ? "Scanning…" : "Rescan" }}
            </button>
          </div>
          <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
          <template v-if="store.scanning">
            <div class="progress">
              <div class="bar" :class="{ 'animate-pulse': store.percent === null }" :style="{ width: (store.percent ?? 100) + '%' }"></div>
            </div>
            <div class="text-fg-dim tabular-nums inline-flex items-center gap-1.5">
              <LoaderCircle v-if="store.percent === null" class="icon animate-spin" />
              <template v-if="store.progress">
                {{ store.progress.phase }}<template v-if="store.progress.total">: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template><template v-else-if="store.progress.done">: {{ store.progress.done }}</template>
              </template>
              <template v-else>Starting…</template>
            </div>
          </template>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.report">
          <h3>Totals</h3>
          <div class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5">
            <span class="text-fg-dim">Size</span><span class="tabular-nums">{{ formatBytes(store.report.total_bytes) }}</span>
            <span class="text-fg-dim">Files</span><span class="tabular-nums">{{ store.report.file_count }}</span>
            <span class="text-fg-dim">Folders</span><span class="tabular-nums">{{ store.report.dir_count }}</span>
          </div>
          <h3 class="mt-2">By type</h3>
          <div class="grid grid-cols-[auto_1fr_auto_auto_auto] gap-x-2.5 gap-y-[3px] items-center">
            <template v-for="t in store.report.by_category" :key="t.category">
              <span class="inline-block w-2.5 h-2.5 rounded-sm shrink-0" :style="{ background: CATEGORY_COLOR[t.category] }"></span>
              <span>{{ CATEGORY_LABEL[t.category] }}</span>
              <span class="tabular-nums text-fg-dim">{{ t.files }}</span>
              <span class="tabular-nums">{{ formatBytes(t.bytes) }}</span>
              <span class="tabular-nums text-fg-dim">{{ percent(t.bytes) }}</span>
            </template>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5 min-h-0" v-if="store.report && store.current">
          <h3>Contents</h3>
          <div class="text-fg-dim">Biggest first, like ncdu. Click a folder to unfold it; bars are relative to the folder shown.</div>
          <div class="max-h-[50vh] overflow-auto text-xs leading-normal tabular-nums">
            <StorageTree :node="store.current" :total="store.current.size" :expanded="expanded" @hover="store.hovered = $event" />
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1 min-h-0 self-stretch">
        <template v-if="store.report && store.current">
          <div class="flex items-center gap-1 tabular-nums">
            <button class="bg-transparent border-none px-1 py-0.5 text-fg hover:bg-transparent hover:text-accent" @click="store.zoomTo(0)">{{ store.report.tree.name || "/" }}</button>
            <template v-for="(n, i) in store.path" :key="n.rel">
              <span class="text-fg-dim">/</span>
              <button class="bg-transparent border-none px-1 py-0.5 text-fg hover:bg-transparent hover:text-accent" @click="store.zoomTo(i + 1)">{{ n.name }}</button>
            </template>
            <span class="text-fg-dim ml-auto">{{ formatBytes(store.current.size) }}</span>
          </div>
          <div class="flex-1 min-h-[420px]">
            <Treemap :node="store.current" :highlight="store.hovered" @open="store.zoomInto" @hover="store.hovered = $event" />
          </div>
          <div class="flex justify-between gap-3 min-h-[18px] tabular-nums">
            <template v-if="focus">
              <span class="truncate flex-1 min-w-0" :title="focus.rel">{{ focus.rel || store.report.tree.name }}</span>
              <span class="text-fg-dim">{{ formatBytes(focus.size) }} · {{ percent(focus.size) }}</span>
            </template>
          </div>
          <div class="text-fg-dim">Click a folder to zoom in, use the path above to go back up.</div>
        </template>
        <div class="text-fg-dim" v-else-if="store.scanning">Scanning… the progress is shown on the left.</div>
        <div class="text-fg-dim" v-else>Pick a folder and scan it to see where the space goes.</div>
      </div>
    </div>
  </div>
</template>
