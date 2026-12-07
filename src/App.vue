<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { goHome, openTool, screen } from "./nav";
import { Info, Monitor, Moon, Sun, TriangleAlert, Wrench } from "lucide-vue-next";
import HomeView from "./views/HomeView.vue";
import MultisampleView from "./views/MultisampleView.vue";
import EditView from "./views/EditView.vue";
import BackupView from "./views/BackupView.vue";
import StorageView from "./views/StorageView.vue";
import ProjectView from "./views/ProjectView.vue";
import HealthView from "./views/HealthView.vue";
import PreviewView from "./views/PreviewView.vue";
import CleanUpView from "./views/CleanUpView.vue";
import RelinkView from "./views/RelinkView.vue";
import ShareView from "./views/ShareView.vue";
import ConvertView from "./views/ConvertView.vue";
import SamplesView from "./views/SamplesView.vue";
import KitView from "./views/KitView.vue";
import RecordTestView from "./views/RecordTestView.vue";
import AboutDialog from "./components/AboutDialog.vue";
import CardPicker from "./components/CardPicker.vue";
import IndexWalkBar from "./components/IndexWalkBar.vue";
import MidiPicker from "./components/MidiPicker.vue";
import VolumeControl from "./components/VolumeControl.vue";
import { useCardStore } from "./stores/card";
import { useHealthStore } from "./stores/health";
import { TOOLS } from "./tools";
import { applyTheme, nextTheme, theme } from "./theme";

const current = computed(() => TOOLS.find((t) => t.id === screen.value) ?? null);
const about = ref(false);
const card = useCardStore();
// The card check runs by itself (after the card is read, again when it changes): its results are
// followed from launch, for Home and Health Check.
const health = useHealthStore();
onMounted(() => {
  void card.init();
  void health.detect();
});

const THEME_ICON = { system: Monitor, dark: Moon, light: Sun } as const;
const THEME_LABEL = { system: "Theme: system", dark: "Theme: dark", light: "Theme: light" } as const;
</script>

<template>
  <div class="flex flex-col h-full">
    <nav class="flex items-center gap-0.5 px-3 pt-2 pb-2 bg-bg-2 border-b border-line">
      <button class="bg-transparent border-none px-1.5 py-1 font-semibold tracking-[.04em] text-fg hover:bg-transparent hover:text-accent" @click="goHome">
        <Wrench class="icon" />Tontools
      </button>
      <template v-if="current">
        <span class="text-fg-dim mx-1.5">/</span>
        <span class="text-fg-dim">{{ current.group }}</span>
        <span class="text-fg-dim mx-1.5">/</span>
        <span class="inline-flex items-center gap-1.5 text-fg"><component :is="current.icon" class="icon text-accent" />{{ current.title }}</span>
      </template>
      <CardPicker />
      <MidiPicker />
      <VolumeControl />
      <button
        class="bg-transparent border-none px-2 py-1 text-fg-dim hover:bg-transparent hover:text-fg"
        :title="THEME_LABEL[theme] + ' · click to change'"
        @click="applyTheme(nextTheme())"
      >
        <component :is="THEME_ICON[theme]" class="icon" />
      </button>
      <button class="bg-transparent border-none px-2 py-1 text-fg-dim hover:bg-transparent hover:text-fg" @click="about = true"><Info class="icon" />About</button>
    </nav>
    <IndexWalkBar />
    <AboutDialog v-if="about" @close="about = false" />
    <div class="msg msg-warn mx-6 mt-4 mb-0 flex items-center gap-2" v-if="current?.status === 'experimental'">
      <TriangleAlert class="icon shrink-0" />
      <span>Experimental: this tool is new and not fully tested yet, its results may be wrong.<template v-if="current.writes"> It writes to the card: back the card up first.</template></span>
    </div>
    <HomeView v-if="screen === 'home'" @open="openTool" />
    <MultisampleView v-else-if="screen === 'new_multisample'" />
    <EditView v-else-if="screen === 'edit'" />
    <BackupView v-else-if="screen === 'sd_backup'" />
    <StorageView v-else-if="screen === 'sd_report'" />
    <ProjectView v-else-if="screen === 'project_inspector'" />
    <HealthView v-else-if="screen === 'card_health'" />
    <PreviewView v-else-if="screen === 'multi_preview'" />
    <CleanUpView v-else-if="screen === 'clean_up'" />
    <RelinkView v-else-if="screen === 'relink'" />
    <ShareView v-else-if="screen === 'share_projects'" />
    <ConvertView v-else-if="screen === 'convert_48k'" />
    <SamplesView v-else-if="screen === 'samples'" />
    <KitView v-else-if="screen === 'kit_generator'" />
    <RecordTestView v-else-if="screen === 'record_test'" />
  </div>
</template>
