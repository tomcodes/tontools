<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { getTauriVersion, getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { TOOLS } from "../tools";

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
  <div class="overlay" @click.self="emit('close')">
    <div class="dialog col" role="dialog" aria-label="About Tontools">
      <div class="dialog-head">
        <h2>Tontools <span class="dim mono" v-if="version">v{{ version }}</span></h2>
        <button @click="emit('close')" aria-label="Close">✕</button>
      </div>
      <p>Tools for building and maintaining multi-samples on the Elektron Tonverk.</p>
      <p>By <a href="#" class="link" @click.prevent="openUrl(INSTAGRAM)">Phonosheet</a></p>
      <p class="dim">
        Builds multi-sampled instruments from a VST rendered in Ableton Live, edits <span class="mono">.elmulti</span> files
        and keeps the SD card backed up. Everything runs locally; no data leaves your computer.
      </p>
      <div class="about-grid">
        <span class="dim">Tools</span><span>{{ available.join(", ") }}</span>
        <span class="dim">Source</span><a href="#" class="link mono" @click.prevent="openUrl(REPO)">github.com/tomcodes/tontools</a>
        <span class="dim">Built with</span><span>Rust, Tauri{{ tauriVersion ? " " + tauriVersion : "" }}, Vue 3</span>
      </div>
      <p class="dim small">
        Unofficial project, not affiliated with or endorsed by Elektron. Tonverk is a trademark of Elektron Music Machines MAV AB.
        Back up your SD card before editing anything on it.
      </p>
    </div>
  </div>
</template>
