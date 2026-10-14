<script setup lang="ts">
import { computed, ref } from "vue";
import HomeView from "./views/HomeView.vue";
import GenerateView from "./views/GenerateView.vue";
import SliceView from "./views/SliceView.vue";
import EditView from "./views/EditView.vue";
import BackupView from "./views/BackupView.vue";
import StorageView from "./views/StorageView.vue";
import ProjectView from "./views/ProjectView.vue";
import HealthView from "./views/HealthView.vue";
import PreviewView from "./views/PreviewView.vue";
import ThinView from "./views/ThinView.vue";
import AboutDialog from "./components/AboutDialog.vue";
import { TOOLS, type ToolId } from "./tools";
import { Info, Wrench } from "lucide-vue-next";

type Screen = "home" | ToolId;
const screen = ref<Screen>("home");
const current = computed(() => TOOLS.find((t) => t.id === screen.value) ?? null);
const about = ref(false);
</script>

<template>
  <div class="layout">
    <nav class="tabs">
      <button class="brand" @click="screen = 'home'"><Wrench class="icon" />Tontools</button>
      <template v-if="current">
        <span class="crumb-sep">/</span>
        <span class="crumb dim">{{ current.group }}</span>
        <span class="crumb-sep">/</span>
        <span class="crumb"><component :is="current.icon" class="icon crumb-icon" />{{ current.title }}</span>
      </template>
      <button class="about-btn" @click="about = true"><Info class="icon" />About</button>
    </nav>
    <AboutDialog v-if="about" @close="about = false" />
    <HomeView v-if="screen === 'home'" @open="screen = $event" />
    <GenerateView v-else-if="screen === 'generate'" />
    <SliceView v-else-if="screen === 'slice'" />
    <EditView v-else-if="screen === 'edit'" />
    <BackupView v-else-if="screen === 'sd_backup'" />
    <StorageView v-else-if="screen === 'sd_report'" />
    <ProjectView v-else-if="screen === 'project_inspector'" />
    <HealthView v-else-if="screen === 'card_health'" />
    <PreviewView v-else-if="screen === 'multi_preview'" />
    <ThinView v-else-if="screen === 'thin_out'" />
  </div>
</template>
