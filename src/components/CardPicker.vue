<script setup lang="ts">
import { ChevronDown, FolderOpen, Lock, RefreshCw, X } from "lucide-vue-next";
import { ref } from "vue";
import { open as pickDir } from "@tauri-apps/plugin-dialog";
import { useCardStore } from "../stores/card";
import SdCardIcon from "./SdCardIcon.vue";

const card = useCardStore();
const menu = ref(false);

async function toggle() {
  menu.value = !menu.value;
  if (menu.value) await card.detect();
}

async function choose(root: string) {
  await card.set(root);
  if (!card.error) menu.value = false;
}

async function locate() {
  const dir = await pickDir({ directory: true, title: "Pick the SD card (or a copy of it)" });
  if (typeof dir === "string") await choose(dir);
}
</script>

<template>
  <div class="relative ml-auto">
    <button
      class="bg-transparent border-none px-2 py-1 hover:bg-transparent hover:text-fg"
      :class="card.root ? 'text-fg' : 'text-warn'"
      :title="card.root ? card.root + (card.readOnly ? ' · write-protected: nothing can be written to it' : '') : 'No SD card selected'"
      @click="toggle"
    >
      <SdCardIcon class="icon" />{{ card.label ?? "No SD card" }}
      <span v-if="card.readOnly" class="inline-flex items-center gap-1 text-[11px] text-warn border border-warn rounded-full px-2 py-px"><Lock class="w-3 h-3" />Write-protected</span>
      <ChevronDown class="icon text-fg-dim" />
    </button>
    <template v-if="menu">
      <div class="fixed inset-0 z-40" @click="menu = false"></div>
      <div class="absolute right-0 top-full mt-1 z-50 w-96 max-w-[calc(100vw-24px)] panel flex flex-col gap-2 shadow-lg">
        <h3>SD Card</h3>
        <div class="text-fg-dim">Every card tool works on this card. A copy of the card on disk works too.</div>
        <div v-if="card.cards.length" class="flex flex-col gap-1.5">
          <button v-for="c in card.cards" :key="c.root" class="justify-start text-left" :class="{ primary: card.root === c.root }" @click="choose(c.root)">
            {{ c.label }} <span class="tabular-nums" :class="card.root === c.root ? '' : 'text-fg-dim'">{{ c.root }}</span>
          </button>
        </div>
        <div v-else class="text-fg-dim">No Tonverk SD card detected.</div>
        <div v-if="card.root && !card.cards.some((c) => c.root === card.root)" class="text-fg-dim tabular-nums truncate" :title="card.root">Current: {{ card.root }}</div>
        <div class="flex gap-2.5 items-center flex-wrap">
          <button @click="card.detect()"><RefreshCw class="icon" />Refresh</button>
          <button @click="locate"><FolderOpen class="icon" />Locate card…</button>
          <button v-if="card.root" @click="card.clear()"><X class="icon" />Forget</button>
        </div>
        <div class="msg msg-err" v-if="card.error">{{ card.error }}</div>
      </div>
    </template>
  </div>
</template>
