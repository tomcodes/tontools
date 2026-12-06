<script setup lang="ts">
import { RefreshCw, Trash2 } from "lucide-vue-next";
import { onMounted } from "vue";
import { ask } from "@tauri-apps/plugin-dialog";
import { useCleanupStore } from "../stores/cleanup";
import { useCardStore } from "../stores/card";
import NoCard from "../components/NoCard.vue";
import { formatBytes } from "../format";

const store = useCleanupStore();
const card = useCardStore();
onMounted(store.detect);

const SHOWN = 500;
const KIND_TEXT = { junk_file: "junk", asd_file: ".asd" } as Record<string, string>;

async function remove() {
  const n = store.files.length;
  const ok = await ask(
    `Delete ${n} junk / .asd file(s) (${formatBytes(store.bytes)}) from the card?\n\nOnly files that still qualify as junk are removed; samples are never touched. This cannot be undone.`,
    { title: "Clean Up", kind: "warning", okLabel: `Delete ${n} file(s)`, cancelLabel: "Cancel" },
  );
  if (ok) await store.remove();
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <NoCard v-if="!store.card" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <h3>Clean Up</h3>
          <div class="text-fg-dim">
            Files computers leave on the card (.DS_Store, ._ files, Thumbs.db…) and the .asd analysis files Ableton Live writes next to
            samples. The Tonverk ignores them; deleting them only frees space. Do this with the card out of the Tonverk.
          </div>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums" v-if="store.scannedFor">
            <span class="text-fg-dim">Junk files</span><span>{{ store.junkCount }}</span>
            <span class="text-fg-dim">.asd files</span><span>{{ store.asdCount }}</span>
            <span class="text-fg-dim">Space</span><span>{{ formatBytes(store.bytes) }}</span>
          </div>
          <div class="text-fg-dim" v-else-if="store.scanning">Looking for junk…</div>
          <div class="msg msg-warn" v-if="card.readOnly">The card is mounted read-only, nothing can be deleted. Unlock the SD card (the switch on its side) or remount the disk read-write, then refresh.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="card.readOnly || !store.files.length || store.deleting || store.scanning" @click="remove">
              <Trash2 class="icon" />{{ store.deleting ? "Deleting…" : `Delete ${store.files.length} file(s)…` }}
            </button>
            <button :disabled="store.scanning || store.deleting" @click="store.scan(true)"><RefreshCw class="icon" />Refresh</button>
          </div>
          <div class="msg" :class="store.result.failed ? 'msg-err' : 'msg-ok'" v-if="store.result">{{ store.result.text }}</div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="panel flex flex-col gap-2.5" v-if="store.scannedFor">
          <h3>Files</h3>
          <div class="list-box max-h-[70vh] tabular-nums" v-if="store.files.length">
            <div v-for="f in store.files.slice(0, SHOWN)" :key="f.rel" class="grid grid-cols-[minmax(0,1fr)_auto_auto] gap-3" :title="f.rel">
              <span class="truncate">{{ f.rel }}</span>
              <span class="text-fg-dim">{{ KIND_TEXT[f.kind] }}</span>
              <span class="text-fg-dim text-right w-20">{{ formatBytes(f.size) }}</span>
            </div>
            <div class="text-fg-dim" v-if="store.files.length > SHOWN">… and {{ store.files.length - SHOWN }} more</div>
          </div>
          <div class="text-fg-dim" v-else>Nothing to clean: the card holds no junk and no .asd file.</div>
        </div>
      </div>
    </div>
  </div>
</template>
