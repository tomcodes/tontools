<script setup lang="ts">
import { ref } from "vue";
import GenerateView from "./views/GenerateView.vue";
import SliceView from "./views/SliceView.vue";
import EditView from "./views/EditView.vue";

type Tab = "generate" | "slice" | "edit";
const tab = ref<Tab>("generate");
const tabs: { id: Tab; label: string }[] = [
  { id: "generate", label: "Generate" },
  { id: "slice", label: "Slice" },
  { id: "edit", label: "Edit" },
];
</script>

<template>
  <div class="layout">
    <nav class="tabs">
      <span class="brand">tonverk-kit</span>
      <button v-for="t in tabs" :key="t.id" :class="{ active: tab === t.id }" @click="tab = t.id">{{ t.label }}</button>
    </nav>
    <GenerateView v-if="tab === 'generate'" />
    <SliceView v-else-if="tab === 'slice'" />
    <EditView v-else />
  </div>
</template>
