<script setup lang="ts">
import { ref } from "vue";
import HomeView from "./views/HomeView.vue";
import GenerateView from "./views/GenerateView.vue";
import SliceView from "./views/SliceView.vue";
import EditView from "./views/EditView.vue";
import { availableTools, type ToolId } from "./tools";

type Screen = "home" | ToolId;
const screen = ref<Screen>("home");
const tabs = availableTools();
</script>

<template>
  <div class="layout">
    <nav class="tabs">
      <button class="brand" :class="{ active: screen === 'home' }" @click="screen = 'home'">Tontools</button>
      <button v-for="t in tabs" :key="t.id" :class="{ active: screen === t.id }" @click="screen = t.id">{{ t.title }}</button>
    </nav>
    <HomeView v-if="screen === 'home'" @open="screen = $event" />
    <GenerateView v-else-if="screen === 'generate'" />
    <SliceView v-else-if="screen === 'slice'" />
    <EditView v-else-if="screen === 'edit'" />
  </div>
</template>
