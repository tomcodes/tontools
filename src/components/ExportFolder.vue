<script setup lang="ts">
import { FolderOpen, LoaderCircle } from "lucide-vue-next";
import { open } from "@tauri-apps/plugin-dialog";
import { useMultisampleStore } from "../stores/multisample";

/** The DAW's export folder, watched for the open multi-sample's render (stores/multisample.ts). */
const store = useMultisampleStore();

async function pick() {
  const dir = await open({ directory: true, title: "The folder your DAW exports audio to", defaultPath: store.exportDir ?? undefined });
  if (typeof dir === "string") store.exportDir = dir;
}
</script>

<template>
  <div class="flex flex-col gap-1.5">
    <div class="field">
      <label>Export folder</label>
      <button @click="pick"><FolderOpen class="icon" />{{ store.exportDir ? "Change…" : "Choose…" }}</button>
    </div>
    <div class="tabular-nums truncate text-fg-dim" v-if="store.exportDir" :title="store.exportDir">{{ store.exportDir }}</div>
    <div class="text-fg-dim flex items-center gap-1.5" v-if="store.watching"><LoaderCircle class="icon animate-spin shrink-0" />Waiting for the render in this folder…</div>
    <div class="text-fg-dim text-[13px]" v-else-if="!store.exportDir">Choose the folder your DAW exports audio to: the render is picked up as soon as it is exported there.</div>
    <div class="msg msg-err" v-if="store.watchError">{{ store.watchError }}</div>
  </div>
</template>
