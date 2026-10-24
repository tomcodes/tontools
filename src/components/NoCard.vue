<script setup lang="ts">
import { FolderOpen, RefreshCw } from "lucide-vue-next";
import { open as pickDir } from "@tauri-apps/plugin-dialog";
import { useCardStore } from "../stores/card";
import SdCardIcon from "./SdCardIcon.vue";

const card = useCardStore();

async function locate() {
  const dir = await pickDir({ directory: true, title: "Pick the SD card (or a copy of it)" });
  if (typeof dir === "string") await card.set(dir);
}
</script>

<template>
  <div class="panel flex flex-col gap-2.5">
    <h3 class="flex items-center gap-1.5"><SdCardIcon class="icon text-warn" />No SD card</h3>
    <div class="text-fg-dim">
      No Tonverk SD card selected. Plug it in and refresh, or locate it by hand: the folder holding Elektron and User, on the card or a copy of it.
      The card is shared by every tool and can be changed in the top bar.
    </div>
    <div class="flex gap-2.5 items-center">
      <button @click="card.detect(true)"><RefreshCw class="icon" />Refresh</button>
      <button @click="locate"><FolderOpen class="icon" />Locate card…</button>
    </div>
    <div class="msg msg-err" v-if="card.error">{{ card.error }}</div>
  </div>
</template>
