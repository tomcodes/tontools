<script setup lang="ts">
import { computed, ref } from "vue";
import HomeView from "./views/HomeView.vue";
import GenerateView from "./views/GenerateView.vue";
import SliceView from "./views/SliceView.vue";
import EditView from "./views/EditView.vue";
import BackupView from "./views/BackupView.vue";
import { TOOLS, type ToolId } from "./tools";

type Screen = "home" | ToolId;
const screen = ref<Screen>("home");
const current = computed(() => TOOLS.find((t) => t.id === screen.value) ?? null);
</script>

<template>
  <div class="layout">
    <nav class="tabs">
      <button class="brand" @click="screen = 'home'">Tontools</button>
      <template v-if="current">
        <span class="crumb-sep">/</span>
        <span class="crumb dim">{{ current.group }}</span>
        <span class="crumb-sep">/</span>
        <span class="crumb">{{ current.title }}</span>
      </template>
    </nav>
    <HomeView v-if="screen === 'home'" @open="screen = $event" />
    <GenerateView v-else-if="screen === 'generate'" />
    <SliceView v-else-if="screen === 'slice'" />
    <EditView v-else-if="screen === 'edit'" />
    <BackupView v-else-if="screen === 'sd_backup'" />
  </div>
</template>
