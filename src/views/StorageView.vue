<script setup lang="ts">
import { ChartPie, FolderOpen, RefreshCw } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { CATEGORY_COLOR, CATEGORY_LABEL, useStorageStore } from "../stores/storage";
import Treemap from "../components/Treemap.vue";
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
</script>

<template>
  <div class="screen storage">
    <div class="row" style="flex: 1; min-height: 0">
      <div class="col" style="width: 320px; flex-shrink: 0">
        <div class="panel col">
          <h3>Folder</h3>
          <div class="dim">Pick the SD card's User folder, or any folder on disk.</div>
          <div v-if="store.cards.length" class="col" style="gap: 6px">
            <button
              v-for="c in store.cards"
              :key="c.root"
              :class="{ primary: store.root === c.user_dir }"
              @click="store.setRoot(c.user_dir)"
              style="text-align: left"
            >
              {{ c.label }} <span class="dim mono">{{ c.user_dir }}</span>
            </button>
          </div>
          <div class="actions">
            <button @click="store.detect()"><RefreshCw class="icon" />Refresh</button>
            <button @click="pickRoot"><FolderOpen class="icon" />Choose folder…</button>
          </div>
          <div class="dim mono ellipsis" v-if="store.root" :title="store.root">{{ store.root }}</div>
          <div class="actions">
            <button class="primary" :disabled="!store.root || store.scanning" @click="store.scan()">
              <ChartPie class="icon" />
              {{ store.scanning ? "Scanning…" : store.report ? "Rescan" : "Scan" }}
            </button>
          </div>
          <div class="msg err" v-if="store.error">{{ store.error }}</div>
        </div>

        <div class="panel col" v-if="store.report">
          <h3>Totals</h3>
          <div class="totals">
            <span class="dim">Size</span><span class="mono">{{ formatBytes(store.report.total_bytes) }}</span>
            <span class="dim">Files</span><span class="mono">{{ store.report.file_count }}</span>
            <span class="dim">Folders</span><span class="mono">{{ store.report.dir_count }}</span>
          </div>
          <h3 style="margin-top: 8px">By type</h3>
          <div class="legend">
            <template v-for="t in store.report.by_category" :key="t.category">
              <span class="swatch" :style="{ background: CATEGORY_COLOR[t.category] }"></span>
              <span>{{ CATEGORY_LABEL[t.category] }}</span>
              <span class="mono dim">{{ t.files }}</span>
              <span class="mono">{{ formatBytes(t.bytes) }}</span>
              <span class="mono dim">{{ percent(t.bytes) }}</span>
            </template>
          </div>
        </div>

        <div class="panel col" v-if="store.report">
          <h3>Largest files</h3>
          <div class="largest mono">
            <div v-for="f in store.report.largest" :key="f.rel" class="largest-row" :title="f.rel">
              <span class="swatch" :style="{ background: CATEGORY_COLOR[f.category] }"></span>
              <span class="ellipsis">{{ f.rel }}</span>
              <span class="dim">{{ formatBytes(f.size) }}</span>
            </div>
          </div>
        </div>
      </div>

      <div class="col" style="flex: 1; min-height: 0; align-self: stretch">
        <template v-if="store.report && store.current">
          <div class="crumbs mono">
            <button class="crumb-btn" @click="store.zoomTo(0)">{{ store.report.tree.name || "/" }}</button>
            <template v-for="(n, i) in store.path" :key="n.rel">
              <span class="crumb-sep">/</span>
              <button class="crumb-btn" @click="store.zoomTo(i + 1)">{{ n.name }}</button>
            </template>
            <span class="dim" style="margin-left: auto">{{ formatBytes(store.current.size) }}</span>
          </div>
          <div class="map">
            <Treemap :node="store.current" @open="store.zoomInto" @hover="store.hovered = $event" />
          </div>
          <div class="status mono">
            <template v-if="focus">
              <span class="ellipsis" :title="focus.rel">{{ focus.rel || store.report.tree.name }}</span>
              <span class="dim">{{ formatBytes(focus.size) }} · {{ percent(focus.size) }}</span>
            </template>
          </div>
          <div class="dim">Click a folder to zoom in, use the path above to go back up.</div>
        </template>
        <div class="dim" v-else-if="store.scanning">Scanning…</div>
        <div class="dim" v-else>Pick a folder and scan it to see where the space goes.</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.storage { display: flex; flex-direction: column; }
.totals { display: grid; grid-template-columns: auto 1fr; gap: 2px 12px; }
.legend { display: grid; grid-template-columns: auto 1fr auto auto auto; gap: 3px 10px; align-items: center; }
.swatch { display: inline-block; width: 10px; height: 10px; border-radius: 2px; flex-shrink: 0; }
.largest { max-height: 280px; overflow: auto; font-size: 12px; line-height: 1.5; }
.largest-row { display: flex; gap: 8px; align-items: center; }
.largest-row .ellipsis { flex: 1; min-width: 0; }
.crumbs { display: flex; align-items: center; gap: 4px; }
.crumbs .crumb-sep { color: var(--fg-dim); }
.crumb-btn { background: transparent; border: none; padding: 2px 4px; color: var(--fg); }
.crumb-btn:hover { color: var(--accent); }
.map { flex: 1; min-height: 420px; }
.status { display: flex; justify-content: space-between; gap: 12px; min-height: 18px; }
.status .ellipsis { flex: 1; min-width: 0; }
</style>
