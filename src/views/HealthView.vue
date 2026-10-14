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
</script>

<template>
  <div class="screen">
    <div class="row">
      <div class="col" style="width: 320px; flex-shrink: 0">
        <div class="panel col">
          <h3>SD Card · User folder</h3>
          <div v-if="store.cards.length" class="col" style="gap: 6px">
            <button v-for="c in store.cards" :key="c.root" :class="{ primary: store.userDir === c.user_dir }" @click="store.setUserDir(c.user_dir)" style="text-align: left">
              {{ c.label }} <span class="dim mono">{{ c.user_dir }}</span>
            </button>
          </div>
          <div v-else class="dim">No Tonverk SD card detected. Plug it in and refresh, or locate the User folder by hand.</div>
          <div class="actions">
            <button @click="store.detect()"><RefreshCw class="icon" />Refresh</button>
            <button @click="pickUserDir"><FolderOpen class="icon" />Locate User folder…</button>
          </div>
          <div class="dim mono ellipsis" v-if="store.userDir" :title="store.userDir">{{ store.userDir }}</div>
          <div class="actions">
            <button class="primary" :disabled="!store.userDir || store.checking" @click="store.check()">
              <HeartPulse class="icon" />
              {{ store.checking ? "Checking…" : store.report ? "Check again" : "Check card" }}
            </button>
          </div>
          <div class="dim">
            Reads every project, every .elmulti and every audio file header under User. Nothing is written unless you delete junk below.
          </div>
        </div>

        <div class="panel col" v-if="store.report">
          <h3>Scanned</h3>
          <div class="facts">
            <span class="dim">Projects</span><span class="mono">{{ store.report.projects }}</span>
            <span class="dim">Multi-samples</span><span class="mono">{{ store.report.elmultis }}</span>
            <span class="dim">Audio files</span><span class="mono">{{ store.report.audio_files }}</span>
          </div>
        </div>

        <div class="panel col" v-if="store.report && store.junkPaths.length">
          <h3>Clean up</h3>
          <div class="dim">{{ store.junkPaths.length }} junk and .asd file(s), {{ formatBytes(store.junkBytes) }}. Do this with the card out of the Tonverk.</div>
          <div class="actions">
            <button @click="deleteJunk"><Trash2 class="icon" />Delete junk files…</button>
          </div>
          <div class="msg ok" v-if="store.deleteResult">{{ store.deleteResult }}</div>
        </div>
      </div>

      <div class="col" style="flex: 1">
        <div class="msg err" v-if="store.error">{{ store.error }}</div>
        <div class="panel col" v-if="store.checking">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="dim mono">
            <template v-if="store.progress">
              {{ store.progress.phase }}<template v-if="store.progress.total">: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template>
            </template>
            <template v-else>Starting…</template>
          </div>
        </div>

        <template v-if="store.report">
          <div class="stats">
            <div class="stat" :class="{ bad: store.report.errors }">
              <div class="value mono">{{ store.report.errors }}</div>
              <div class="label">errors</div>
            </div>
            <div class="stat" :class="{ warn: store.report.warnings }">
              <div class="value mono">{{ store.report.warnings }}</div>
              <div class="label">warnings</div>
            </div>
            <div class="stat">
              <div class="value mono">{{ store.report.unused.length }}</div>
              <div class="label">unused audio files ({{ formatBytes(store.report.unused_bytes) }})</div>
            </div>
          </div>

          <div class="panel col">
            <h3>Findings</h3>
            <div class="dim" v-if="!store.report.by_kind.length">Nothing to report: every reference resolves and the card is clean.</div>
            <div v-for="k in store.report.by_kind" :key="k.kind" class="finding">
              <div class="finding-head" @click="toggle(k.kind)">
                <span class="sev" :class="k.severity">{{ k.severity }}</span>
                <span class="finding-title">{{ KIND_LABEL[k.kind] }}</span>
                <span class="mono dim">{{ k.count }}<template v-if="k.bytes"> · {{ formatBytes(k.bytes) }}</template></span>
                <span class="dim">{{ store.openKind === k.kind ? "▾" : "▸" }}</span>
              </div>
              <template v-if="store.openKind === k.kind">
                <div class="dim hint">{{ KIND_HINT[k.kind] }}</div>
                <div class="list mono">
                  <div v-for="i in store.issuesOf(k.kind).slice(0, SHOWN)" :key="i.path" class="issue" :title="`${i.path}\n${i.detail}`">
                    <span class="ellipsis">{{ i.path }}</span>
                    <span class="dim ellipsis">{{ i.detail }}</span>
                  </div>
                  <div class="dim" v-if="k.count > SHOWN">… and {{ k.count - SHOWN }} more</div>
                </div>
              </template>
            </div>
          </div>

          <div class="panel col">
            <h3>Unused audio</h3>
            <div class="dim">
              Audio files under User that no project and no .elmulti references, largest first. Not junk: a sample library
              you browse from the Tonverk is "unused" until a project loads something from it.
            </div>
            <div class="list mono" v-if="store.report.unused.length">
              <div v-for="u in store.report.unused.slice(0, SHOWN)" :key="u.rel" class="issue" :title="u.rel">
                <span class="ellipsis">{{ u.rel }}</span>
                <span class="dim">{{ formatBytes(u.size) }}</span>
              </div>
              <div class="dim" v-if="store.report.unused.length > SHOWN">… and {{ store.report.unused.length - SHOWN }} more</div>
            </div>
            <div class="dim" v-else>Every audio file is referenced by a project or a multi-sample.</div>
          </div>
        </template>
        <div class="dim" v-else-if="!store.checking && !store.error">Pick the card and run the check.</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.stat.bad .value { color: var(--bad); }
.stat.warn .value { color: var(--warn); }
.facts { display: grid; grid-template-columns: auto 1fr; gap: 3px 16px; }
.finding { border-top: 1px solid var(--bg-3); padding: 6px 0; }
.finding:first-of-type { border-top: none; }
.finding-head { display: flex; gap: 10px; align-items: center; cursor: pointer; }
.finding-head:hover .finding-title { color: var(--accent); }
.finding-title { flex: 1; }
.sev { font-size: 10px; text-transform: uppercase; letter-spacing: 0.06em; padding: 1px 6px; border-radius: 3px; background: var(--bg-3); color: var(--fg-dim); width: 64px; text-align: center; }
.sev.error { color: var(--bad); }
.sev.warning { color: var(--warn); }
.hint { margin: 4px 0 6px 74px; }
.list { max-height: 320px; overflow: auto; background: var(--bg-3); border-radius: 4px; padding: 8px 10px; font-size: 12px; line-height: 1.5; }
.issue { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: 12px; }
.issue .dim:last-child { text-align: right; }
</style>
