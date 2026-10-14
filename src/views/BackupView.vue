<script setup lang="ts">
import { FolderOpen, HardDrive, RefreshCw, X } from "lucide-vue-next";
import { onMounted } from "vue";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useBackupStore } from "../stores/backup";
import { formatBytes, formatDuration } from "../format";

const store = useBackupStore();
onMounted(store.detect);

async function pickSource() {
  const dir = await open({ directory: true, title: "Pick the User folder of the SD card" });
  if (typeof dir === "string") store.setSource(dir);
}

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
    title: "Back up User folder",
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
  <div class="screen">
    <div class="row">
      <div class="col" style="width: 420px">
        <div class="panel col">
          <h3>SD Card · User folder</h3>
          <div class="dim">
            Only the <span class="mono">User</span> folder of the card is backed up: your projects, presets, multi-sampled
            instruments, drum sets and single samples. The factory <span class="mono">Elektron</span> folder and the hidden
            <span class="mono">.system</span> folder are left out.
          </div>
          <div v-if="store.cards.length" class="col" style="gap: 6px">
            <button
              v-for="c in store.cards"
              :key="c.root"
              :class="{ primary: store.source === c.user_dir }"
              @click="store.setSource(c.user_dir)"
              style="text-align: left"
            >
              {{ c.label }} <span class="dim mono">{{ c.user_dir }}</span>
            </button>
          </div>
          <div v-else class="dim">No Tonverk SD card detected. Plug it in and refresh, or locate the card's User folder by hand. Any other folder is refused.</div>
          <div class="actions">
            <button @click="store.detect()"><RefreshCw class="icon" />Refresh</button>
            <button @click="pickSource"><FolderOpen class="icon" />Locate User folder…</button>
          </div>
          <div class="dim mono ellipsis" v-if="store.source" :title="store.source">{{ store.source }}</div>
        </div>

        <div class="panel col">
          <h3>Backup Folder</h3>
          <div class="dim">
            One folder, kept in sync: new and modified files are copied over, files removed from the card are kept in the backup.
          </div>
          <div class="actions">
            <button @click="pickDest"><FolderOpen class="icon" />Choose folder…</button>
          </div>
          <div class="dim mono ellipsis" v-if="store.dest" :title="store.dest">{{ store.dest }}</div>
        </div>
      </div>

      <div class="col" style="flex: 1">
        <div class="stats" v-if="store.scan">
          <div class="stat">
            <div class="value mono">{{ store.scan.to_copy.length }}</div>
            <div class="label">files to copy ({{ formatBytes(store.scan.to_copy_bytes) }})</div>
          </div>
          <div class="stat">
            <div class="value mono">{{ store.scan.unchanged_files }}</div>
            <div class="label">unchanged ({{ formatBytes(store.scan.unchanged_bytes) }})</div>
          </div>
          <div class="stat">
            <div class="value mono">{{ store.scan.extra.length }}</div>
            <div class="label">only in the backup ({{ formatBytes(store.scan.extra_bytes) }})</div>
          </div>
        </div>
        <div class="dim" v-else-if="store.scanning">Scanning…</div>
        <div class="dim" v-else>Pick the SD card and a backup folder to see what would be copied.</div>

        <div class="msg err" v-if="store.error">{{ store.error }}</div>

        <div class="panel col" v-if="store.scan && store.scan.extra.length">
          <h3>Deleted on the card</h3>
          <div class="dim">
            These {{ store.scan.extra.length }} file(s) are in the backup but no longer on the card. They are kept unless you
            confirm their deletion below. This cannot be undone.
          </div>
          <div class="extra-list mono">
            <div v-for="f in store.scan.extra.slice(0, 200)" :key="f.rel">{{ f.rel }} <span class="dim">{{ formatBytes(f.size) }}</span></div>
            <div v-if="store.scan.extra.length > 200" class="dim">… and {{ store.scan.extra.length - 200 }} more</div>
          </div>
          <label class="check">
            <input type="checkbox" v-model="store.deleteExtras" :disabled="store.running" />
            Also delete these {{ store.scan.extra.length }} file(s) from the backup
          </label>
        </div>

        <div class="panel col">
          <h3>Run</h3>
          <div class="actions">
            <button class="primary" :disabled="!store.ready || !store.hasWork" @click="startWithConfirmation">
              <HardDrive class="icon" />
              <template v-if="!store.scan || store.hasWork">
                Back up User folder<template v-if="store.deleteExtras && store.scan?.extra.length"> and delete {{ store.scan.extra.length }} file(s)</template>
              </template>
              <template v-else>User folder is up to date</template>
            </button>
            <button v-if="store.running" @click="store.cancel()"><X class="icon" />Cancel</button>
          </div>

          <template v-if="store.running && store.progress">
            <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
            <div class="dim mono">
              {{ store.percent }}% · {{ store.progress.done_files }} / {{ store.progress.total_files }} files ·
              {{ formatBytes(store.progress.done_bytes) }} / {{ formatBytes(store.progress.total_bytes) }}
              <template v-if="store.etaSecs !== null"> · about {{ formatDuration(store.etaSecs) }} left</template>
            </div>
            <div class="dim mono ellipsis" :title="store.progress.current">{{ store.progress.current }}</div>
          </template>

          <div class="msg" :class="store.summary.cancelled || store.summary.errors.length ? 'warn' : 'ok'" v-if="store.summary">
            <div v-if="store.summary.cancelled">Cancelled.</div>
            <div>
              {{ store.summary.copied_files }} file(s) copied ({{ formatBytes(store.summary.copied_bytes) }}), {{ store.summary.unchanged_files }} unchanged<template v-if="store.summary.deleted_files">, {{ store.summary.deleted_files }} deleted from the backup</template><template v-if="store.summary.extra_files">, {{ store.summary.extra_files }} kept although gone from the card</template>.
            </div>
            <div v-if="store.summary.errors.length">{{ store.summary.errors.length }} error(s):</div>
            <div v-for="(e, i) in store.summary.errors.slice(0, 10)" :key="i" class="mono">{{ e }}</div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
