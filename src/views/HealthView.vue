<script setup lang="ts">
import { FolderOpen, HeartPulse, RefreshCw, Trash2 } from "lucide-vue-next";
import { onMounted } from "vue";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { KIND_HINT, KIND_LABEL, useHealthStore } from "../stores/health";
import { formatBytes } from "../format";
import type { IssueKind } from "../types";

const store = useHealthStore();
onMounted(store.detect);

const SHOWN = 300;

async function pickUserDir() {
  const dir = await open({ directory: true, title: "Pick the User folder of the SD card" });
  if (typeof dir === "string") store.setUserDir(dir);
}

function toggle(kind: IssueKind) {
  store.openKind = store.openKind === kind ? null : kind;
}

async function deleteJunk() {
  const n = store.junkPaths.length;
  const ok = await ask(`Delete ${n} junk / .asd file(s) (${formatBytes(store.junkBytes)}) from the card?\n\nOnly files that still qualify as junk are removed; samples are never touched. This cannot be undone.`, {
    title: "Delete junk files",
    kind: "warning",
    okLabel: `Delete ${n} file(s)`,
    cancelLabel: "Cancel",
  });
  if (ok) await store.deleteJunk();
}

const SEVERITY_CLASS: Record<string, string> = { error: "text-bad", warning: "text-warn", info: "text-fg-dim" };
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>SD Card · User folder</h3>
          <div v-if="store.cards.length" class="flex flex-col gap-1.5">
            <button v-for="c in store.cards" :key="c.root" class="justify-start text-left" :class="{ primary: store.userDir === c.user_dir }" @click="store.setUserDir(c.user_dir)">
              {{ c.label }} <span class="text-fg-dim tabular-nums">{{ c.user_dir }}</span>
            </button>
          </div>
          <div v-else class="text-fg-dim">No Tonverk SD card detected. Plug it in and refresh, or locate the User folder by hand.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button @click="store.detect()"><RefreshCw class="icon" />Refresh</button>
            <button @click="pickUserDir"><FolderOpen class="icon" />Locate User folder…</button>
          </div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.userDir" :title="store.userDir">{{ store.userDir }}</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.userDir || store.checking" @click="store.check()">
              <HeartPulse class="icon" />
              {{ store.checking ? "Checking…" : store.report ? "Check again" : "Check card" }}
            </button>
          </div>
          <div class="text-fg-dim">
            Reads every project, every .elmulti and every audio file header under User. Nothing is written unless you delete junk below.
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.report">
          <h3>Scanned</h3>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]">
            <span class="text-fg-dim">Projects</span><span class="tabular-nums">{{ store.report.projects }}</span>
            <span class="text-fg-dim">Multi-samples</span><span class="tabular-nums">{{ store.report.elmultis }}</span>
            <span class="text-fg-dim">Audio files</span><span class="tabular-nums">{{ store.report.audio_files }}</span>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.report && store.junkPaths.length">
          <h3>Clean up</h3>
          <div class="text-fg-dim">{{ store.junkPaths.length }} junk and .asd file(s), {{ formatBytes(store.junkBytes) }}. Do this with the card out of the Tonverk.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button @click="deleteJunk"><Trash2 class="icon" />Delete junk files…</button>
          </div>
          <div class="msg msg-ok" v-if="store.deleteResult">{{ store.deleteResult }}</div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="panel flex flex-col gap-2.5" v-if="store.checking">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums">
            <template v-if="store.progress">
              {{ store.progress.phase }}<template v-if="store.progress.total">: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template>
            </template>
            <template v-else>Starting…</template>
          </div>
        </div>

        <template v-if="store.report">
          <div class="grid grid-cols-3 gap-3">
            <div class="stat">
              <div class="stat-value" :class="{ 'text-bad': store.report.errors }">{{ store.report.errors }}</div>
              <div class="stat-label">errors</div>
            </div>
            <div class="stat">
              <div class="stat-value" :class="{ 'text-warn': store.report.warnings }">{{ store.report.warnings }}</div>
              <div class="stat-label">warnings</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ store.report.unused.length }}</div>
              <div class="stat-label">unused audio files ({{ formatBytes(store.report.unused_bytes) }})</div>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>Findings</h3>
            <div class="text-fg-dim" v-if="!store.report.by_kind.length">Nothing to report: every reference resolves and the card is clean.</div>
            <div v-for="k in store.report.by_kind" :key="k.kind" class="border-t border-bg-3 first-of-type:border-t-0 py-1.5">
              <div class="group flex gap-2.5 items-center cursor-pointer" @click="toggle(k.kind)">
                <span class="text-[10px] uppercase tracking-[.06em] px-1.5 py-px rounded-[3px] bg-bg-3 w-16 text-center" :class="SEVERITY_CLASS[k.severity]">{{ k.severity }}</span>
                <span class="flex-1 group-hover:text-accent">{{ KIND_LABEL[k.kind] }}</span>
                <span class="tabular-nums text-fg-dim">{{ k.count }}<template v-if="k.bytes"> · {{ formatBytes(k.bytes) }}</template></span>
                <span class="text-fg-dim">{{ store.openKind === k.kind ? "▾" : "▸" }}</span>
              </div>
              <template v-if="store.openKind === k.kind">
                <div class="text-fg-dim mt-1 mb-1.5 ml-[74px]">{{ KIND_HINT[k.kind] }}</div>
                <div class="list-box max-h-80 tabular-nums">
                  <div v-for="i in store.issuesOf(k.kind).slice(0, SHOWN)" :key="i.path" class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-3" :title="`${i.path}\n${i.detail}`">
                    <span class="truncate">{{ i.path }}</span>
                    <span class="text-fg-dim truncate text-right">{{ i.detail }}</span>
                  </div>
                  <div class="text-fg-dim" v-if="k.count > SHOWN">… and {{ k.count - SHOWN }} more</div>
                </div>
              </template>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>Unused audio</h3>
            <div class="text-fg-dim">
              Audio files under User that no project and no .elmulti references, largest first. Not junk: a sample library
              you browse from the Tonverk is "unused" until a project loads something from it.
            </div>
            <div class="list-box max-h-80 tabular-nums" v-if="store.report.unused.length">
              <div v-for="u in store.report.unused.slice(0, SHOWN)" :key="u.rel" class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-3" :title="u.rel">
                <span class="truncate">{{ u.rel }}</span>
                <span class="text-fg-dim text-right">{{ formatBytes(u.size) }}</span>
              </div>
              <div class="text-fg-dim" v-if="store.report.unused.length > SHOWN">… and {{ store.report.unused.length - SHOWN }} more</div>
            </div>
            <div class="text-fg-dim" v-else>Every audio file is referenced by a project or a multi-sample.</div>
          </div>
        </template>
        <div class="text-fg-dim" v-else-if="!store.checking && !store.error">Pick the card and run the check.</div>
      </div>
    </div>
  </div>
</template>
