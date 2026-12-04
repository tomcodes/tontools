<script setup lang="ts">
import { ChevronDown, ChevronRight, Folder, FolderOpen, HardDrive, LoaderCircle, X } from "lucide-vue-next";
import { computed, onMounted, reactive, watch } from "vue";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useBackupStore } from "../stores/backup";
import type { FileEntry } from "../types";
import { useCardStore } from "../stores/card";
import NoCard from "../components/NoCard.vue";
import { formatBytes, formatDuration } from "../format";

const store = useBackupStore();
const card = useCardStore();
onMounted(store.detect);

/** A folder of the files to copy, with the totals of everything below it. */
interface CopyFolder {
  /** Path from the card root; also the key of `toggled`. */
  rel: string;
  /** Shown name: several folders when a chain of single sub-folders was merged ("User/Projects"). */
  name: string;
  folders: CopyFolder[];
  files: FileEntry[];
  count: number;
  modified: number;
  bytes: number;
}

type CopyRow = { kind: "folder"; depth: number; node: CopyFolder } | { kind: "file"; depth: number; file: FileEntry } | { kind: "more"; depth: number; rel: string; count: number };

/** Files listed at most in one open folder. */
const FILES_SHOWN = 500;
const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" }).compare;
const baseName = (rel: string) => rel.slice(rel.lastIndexOf("/") + 1);

/** The files to copy as a folder tree, folded by default (a first backup of a card is tens of
 * thousands of files). */
const toCopy = computed(() => {
  const files = store.scan?.to_copy ?? [];
  const top: CopyFolder = { rel: "", name: "", folders: [], files: [], count: 0, modified: 0, bytes: 0 };
  const byRel = new Map<string, CopyFolder>([["", top]]);
  const folder = (rel: string): CopyFolder => {
    let node = byRel.get(rel);
    if (node) return node;
    const parent = folder(rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "");
    node = { rel, name: baseName(rel), folders: [], files: [], count: 0, modified: 0, bytes: 0 };
    byRel.set(rel, node);
    parent.folders.push(node);
    return node;
  };
  for (const f of files) {
    const rel = f.rel.replaceAll("\\", "/");
    folder(rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "").files.push(f);
  }
  const finish = (n: CopyFolder): CopyFolder => {
    // A folder holding nothing but one folder is shown merged with it.
    while (n.rel && !n.files.length && n.folders.length === 1) {
      const only = n.folders[0];
      n = { ...only, name: `${n.name}/${only.name}` };
    }
    n.folders = n.folders.map(finish).sort((a, b) => byName(a.name, b.name));
    n.files.sort((a, b) => byName(a.rel, b.rel));
    n.count = n.files.length + n.folders.reduce((s, c) => s + c.count, 0);
    n.modified = n.files.filter((f) => f.modified).length + n.folders.reduce((s, c) => s + c.modified, 0);
    n.bytes = n.files.reduce((s, f) => s + f.size, 0) + n.folders.reduce((s, c) => s + c.bytes, 0);
    return n;
  };
  return finish(top);
});

/** Folders opened or closed by hand. Otherwise a folder is open when it holds only folders, so the tree
 * opens down to the folders that hold the files, those staying closed. */
const toggled = reactive(new Map<string, boolean>());
const isOpen = (n: CopyFolder) => toggled.get(n.rel) ?? n.files.length === 0;
// A new backup folder or card starts from the default again.
watch(() => [store.dest, card.root], () => toggled.clear());

function toggle(n: CopyFolder) {
  toggled.set(n.rel, !isOpen(n));
}

const copyRows = computed<CopyRow[]>(() => {
  const out: CopyRow[] = [];
  const walk = (n: CopyFolder, depth: number) => {
    for (const c of n.folders) {
      out.push({ kind: "folder", depth, node: c });
      if (isOpen(c)) walk(c, depth + 1);
    }
    for (const f of n.files.slice(0, FILES_SHOWN)) out.push({ kind: "file", depth, file: f });
    if (n.files.length > FILES_SHOWN) out.push({ kind: "more", depth, rel: n.rel, count: n.files.length - FILES_SHOWN });
  };
  walk(toCopy.value, 0);
  return out;
});

/** Confirmation before every run, with what is about to happen; deletions get a stronger warning. */
async function startWithConfirmation() {
  const scan = store.scan;
  if (!scan) return;
  const extras = store.deleteExtras ? scan.extra : [];
  const lines = [`Copy ${scan.to_copy.length} file(s) (${formatBytes(scan.to_copy_bytes)}) to:\n${store.dest}`];
  if (extras.length) {
    const preview = extras.slice(0, 5).map((f) => f.rel).join("\n");
    const more = extras.length > 5 ? `\n… and ${extras.length - 5} more` : "";
    lines.push(`Delete ${extras.length} file(s) from the backup:\n${preview}${more}\n\nThey are no longer on the card. This cannot be undone.`);
  }
  const ok = await ask(lines.join("\n\n"), {
    title: "Back up SD card",
    kind: extras.length ? "warning" : "info",
    okLabel: extras.length ? `Delete ${extras.length} file(s) and back up` : "Back up",
    cancelLabel: "Cancel",
  });
  if (!ok) return;
  await store.start();
}

async function pickDest() {
  const dir = await open({ directory: true, title: "Backup folder on disk" });
  if (typeof dir === "string") store.setDest(dir);
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-105 shrink-0">
        <NoCard v-if="!card.root" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <h3>SD Card</h3>
          <div class="text-fg-dim">
            The whole card is backed up: the <span class="tabular-nums">User</span> folder (projects, presets, multi-sampled
            instruments, drum sets, samples), the factory <span class="tabular-nums">Elektron</span> folder and the hidden
            <span class="tabular-nums">.system</span> folder (the project loaded on the device).
          </div>
          <div class="truncate" :title="card.root">{{ card.label }} <span class="text-fg-dim tabular-nums">{{ card.root }}</span></div>
        </div>

        <div class="panel flex flex-col gap-2.5">
          <h3>Backup Folder</h3>
          <div class="text-fg-dim">
            One folder, kept in sync: new and modified files are copied over, files removed from the card are kept in the backup.
          </div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button @click="pickDest"><FolderOpen class="icon" />Choose folder…</button>
          </div>
          <div class="text-fg-dim tabular-nums truncate" v-if="store.dest" :title="store.dest">{{ store.dest }}</div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="panel flex flex-col gap-1.5" v-if="store.scanning || (store.running && !store.progress)">
          <div class="progress">
            <div class="bar" :class="{ 'animate-pulse': store.scanPercent === null }" :style="{ width: (store.scanPercent ?? 100) + '%' }"></div>
          </div>
          <div class="text-fg-dim tabular-nums flex items-center gap-1.5">
            <LoaderCircle v-if="store.scanPercent === null" class="icon animate-spin" />
            <template v-if="store.scanProgress">
              {{ store.scanProgress.phase }}<template v-if="store.scanProgress.total">: {{ store.scanProgress.done }} / {{ store.scanProgress.total }} · {{ store.scanPercent }}%</template><template v-else-if="store.scanProgress.done">: {{ store.scanProgress.done }}</template>
            </template>
            <template v-else>Scanning…</template>
          </div>
        </div>
        <div class="grid grid-cols-3 gap-3" v-if="store.scan">
          <div class="stat">
            <div class="stat-value">{{ store.scan.to_copy.length }}</div>
            <div class="stat-label">files to copy ({{ formatBytes(store.scan.to_copy_bytes) }})</div>
          </div>
          <div class="stat">
            <div class="stat-value">{{ store.scan.unchanged_files }}</div>
            <div class="stat-label">unchanged ({{ formatBytes(store.scan.unchanged_bytes) }})</div>
          </div>
          <div class="stat">
            <div class="stat-value">{{ store.scan.extra.length }}</div>
            <div class="stat-label">only in the backup ({{ formatBytes(store.scan.extra_bytes) }})</div>
          </div>
        </div>
        <div class="text-fg-dim" v-else-if="!store.scanning">Pick the SD card and a backup folder to see what would be copied.</div>

        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

        <div class="msg msg-warn flex flex-col gap-1.5" v-for="d in store.scan?.damaged ?? []" :key="d.rel">
          <div>
            <b>{{ d.rel.replaceAll("\\", "/") }}</b> is incomplete on the card: {{ d.reason }}. The Tonverk was probably
            switched off while it was saving.
          </div>
          <div v-if="d.kept && d.backup_whole">Its copy in the backup is whole: it is left as it is, nothing of it is replaced or deleted.</div>
          <div v-else-if="d.kept">Its copy in the backup is left as it is, but it is not whole either.</div>
          <div v-else>The backup has no copy of it: it is copied as it is.</div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.scan && toCopy.count">
          <h3>To copy</h3>
          <div class="text-fg-dim">
            {{ toCopy.count - toCopy.modified }} new file(s) and {{ toCopy.modified }} modified on the card since the last backup
            (size or date changed): their copy in the backup is replaced. Click a folder to see its files.
          </div>
          <div class="list-box max-h-100 tabular-nums">
            <template v-for="r in copyRows" :key="r.kind === 'folder' ? 'd:' + r.node.rel : r.kind === 'file' ? 'f:' + r.file.rel : 'm:' + r.rel">
              <div
                v-if="r.kind === 'folder'"
                class="flex gap-1.5 items-center py-px pr-1 rounded-[3px] cursor-pointer hover:bg-bg-3"
                :style="{ paddingLeft: 2 + r.depth * 16 + 'px' }"
                :title="r.node.rel"
                @click="toggle(r.node)"
              >
                <ChevronDown v-if="isOpen(r.node)" class="icon shrink-0" /><ChevronRight v-else class="icon shrink-0" />
                <FolderOpen v-if="isOpen(r.node)" class="icon shrink-0 text-fg-dim" /><Folder v-else class="icon shrink-0 text-fg-dim" />
                <span class="truncate">{{ r.node.name }}</span>
                <span class="ml-auto shrink-0 flex gap-2 text-[12px]">
                  <span class="text-accent" v-if="r.node.count - r.node.modified">{{ r.node.count - r.node.modified }} new</span>
                  <span class="text-warn" v-if="r.node.modified">{{ r.node.modified }} modified</span>
                  <span class="text-fg-dim w-16 text-right">{{ formatBytes(r.node.bytes) }}</span>
                </span>
              </div>
              <div v-else-if="r.kind === 'file'" class="flex gap-2 items-baseline pr-1" :style="{ paddingLeft: 24 + r.depth * 16 + 'px' }" :title="r.file.rel">
                <span class="text-[10px] uppercase tracking-[.06em] shrink-0 w-14" :class="r.file.modified ? 'text-warn' : 'text-accent'">{{ r.file.modified ? "modified" : "new" }}</span>
                <span class="truncate">{{ baseName(r.file.rel.replaceAll("\\", "/")) }}</span>
                <span class="text-fg-dim shrink-0 ml-auto w-16 text-right">{{ formatBytes(r.file.size) }}</span>
              </div>
              <div v-else class="text-fg-dim" :style="{ paddingLeft: 24 + r.depth * 16 + 'px' }">… and {{ r.count }} more</div>
            </template>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.scan && store.scan.extra.length">
          <h3>Deleted on the card</h3>
          <div class="text-fg-dim">
            These {{ store.scan.extra.length }} file(s) are in the backup but no longer on the card. They are kept unless you
            confirm their deletion below. This cannot be undone.
          </div>
          <div class="list-box max-h-55 tabular-nums">
            <div v-for="f in store.scan.extra.slice(0, 200)" :key="f.rel">{{ f.rel }} <span class="text-fg-dim">{{ formatBytes(f.size) }}</span></div>
            <div v-if="store.scan.extra.length > 200" class="text-fg-dim">… and {{ store.scan.extra.length - 200 }} more</div>
          </div>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" v-model="store.deleteExtras" :disabled="store.running" />
            Also delete these {{ store.scan.extra.length }} file(s) from the backup
          </label>
        </div>

        <div class="panel flex flex-col gap-2.5">
          <h3>Run</h3>
          <div class="flex gap-2.5 items-center">
            <button class="primary" :disabled="!store.ready || !store.hasWork" @click="startWithConfirmation">
              <HardDrive class="icon" />
              <template v-if="!store.scan || store.hasWork">
                Back up SD card<template v-if="store.deleteExtras && store.scan?.extra.length"> and delete {{ store.scan.extra.length }} file(s)</template>
              </template>
              <template v-else>Backup is up to date</template>
            </button>
            <button v-if="store.running" @click="store.cancel()"><X class="icon" />Cancel</button>
          </div>

          <template v-if="store.running && store.progress">
            <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
            <div class="text-fg-dim tabular-nums">
              {{ store.percent }}% · {{ store.progress.done_files }} / {{ store.progress.total_files }} files ·
              {{ formatBytes(store.progress.done_bytes) }} / {{ formatBytes(store.progress.total_bytes) }}
              <template v-if="store.etaSecs !== null"> · about {{ formatDuration(store.etaSecs) }} left</template>
            </div>
            <div class="text-fg-dim tabular-nums truncate" :title="store.progress.current">{{ store.progress.current }}</div>
          </template>

          <div class="msg" :class="store.summary.cancelled || store.summary.errors.length ? 'msg-warn' : 'msg-ok'" v-if="store.summary">
            <div v-if="store.summary.cancelled">Cancelled.</div>
            <div>
              {{ store.summary.copied_files }} file(s) copied ({{ formatBytes(store.summary.copied_bytes) }}), {{ store.summary.unchanged_files }} unchanged<template v-if="store.summary.deleted_files">, {{ store.summary.deleted_files }} deleted from the backup</template><template v-if="store.summary.extra_files">, {{ store.summary.extra_files }} kept although gone from the card</template>.
            </div>
            <div v-if="store.summary.errors.length">{{ store.summary.errors.length }} error(s):</div>
            <div v-for="(e, i) in store.summary.errors.slice(0, 10)" :key="i" class="tabular-nums">{{ e }}</div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
