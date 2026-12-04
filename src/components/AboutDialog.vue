<script setup lang="ts">
import { X } from "lucide-vue-next";
import { onMounted, onUnmounted, ref } from "vue";
import { getTauriVersion, getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { TOOLS } from "../tools";
import { experimentalUnlocked, toggleExperimental } from "../experimental";

const emit = defineEmits<{ close: [] }>();

const version = ref("");
const tauriVersion = ref("");
const available = TOOLS.filter((t) => t.status === "available").map((t) => t.title);

onMounted(async () => {
  version.value = await getVersion().catch(() => "");
  tauriVersion.value = await getTauriVersion().catch(() => "");
  window.addEventListener("keydown", onKey);
});
onUnmounted(() => window.removeEventListener("keydown", onKey));

const INSTAGRAM = "https://www.instagram.com/phonosheeet/";
const REPO = "https://github.com/tomcodes/tontools";

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") emit("close");
}
</script>

<template>
  <div class="fixed inset-0 bg-[rgb(0_0_0/.55)] flex items-center justify-center z-50" @click.self="emit('close')">
    <div class="w-[520px] max-w-[calc(100vw-40px)] bg-bg-2 border border-line rounded-[10px] px-[22px] py-5 flex flex-col gap-3 [&_p]:m-0 [&_p]:leading-normal" role="dialog" aria-label="About Tontools">
      <div class="flex items-center justify-between">
        <h2 class="m-0 text-xl tracking-[.04em]">Tontools <span class="text-fg-dim tabular-nums select-none" v-if="version" @click.alt="toggleExperimental">v{{ version }}</span></h2>
        <button class="bg-transparent border-none text-fg-dim hover:bg-transparent hover:text-fg" @click="emit('close')" aria-label="Close"><X class="icon" /></button>
      </div>
      <p>A toolbox for the Elektron Tonverk.</p>
      <div class="msg msg-warn" v-if="experimentalUnlocked">
        Experimental tools are shown on Home: they are not checked on the Tonverk yet. Back up your card before using them.
        Alt + click (Option + click on a Mac) the version number to hide them.
      </div>
      <p>By <a href="#" class="text-accent no-underline hover:underline" @click.prevent="openUrl(INSTAGRAM)">Phonosheet</a></p>
      <p class="text-fg-dim">
        Utilities for building multi-sampled instruments and looking after the SD card, with more to come.
        Everything runs locally; no data leaves your computer.
      </p>
      <div class="grid grid-cols-[90px_1fr] gap-x-3 gap-y-1.5 text-[13px]">
        <span class="text-fg-dim">Tools</span><span>{{ available.join(", ") }}</span>
        <span class="text-fg-dim">Source</span><a href="#" class="text-accent no-underline hover:underline" @click.prevent="openUrl(REPO)">github.com/tomcodes/tontools</a>
        <span class="text-fg-dim">Built with</span><span>Rust, Tauri{{ tauriVersion ? " " + tauriVersion : "" }}, Vue 3, Tailwind</span>
      </div>
      <p class="text-fg-dim text-xs">
        Unofficial project, not affiliated with or endorsed by Elektron. Tonverk is a trademark of Elektron Music Machines MAV AB.
        Back up your SD card before editing anything on it.
      </p>
    </div>
  </div>
</template>
