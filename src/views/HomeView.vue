<script setup lang="ts">
import { TOOLS, TOOL_GROUPS, type Tool, type ToolId } from "../tools";

const emit = defineEmits<{ open: [id: ToolId] }>();

const byGroup = (group: string): Tool[] => TOOLS.filter((t) => t.group === group);

function open(tool: Tool) {
  if (tool.status === "available") emit("open", tool.id);
}
</script>

<template>
  <div class="screen home">
    <div class="home-intro">
      <h2>Tontools</h2>
      <div class="dim">Tools for building and maintaining multi-samples on the Elektron Tonverk.</div>
    </div>

    <section v-for="group in TOOL_GROUPS" :key="group" class="home-group">
      <h3>{{ group }}</h3>
      <div class="tool-grid">
        <button
          v-for="tool in byGroup(group)"
          :key="tool.id"
          class="tool-card"
          :class="{ planned: tool.status === 'planned' }"
          :disabled="tool.status === 'planned'"
          @click="open(tool)"
        >
          <div class="tool-head">
            <span class="tool-title">{{ tool.title }}</span>
            <span v-if="tool.status === 'planned'" class="tool-badge">Coming soon</span>
          </div>
          <div class="tool-desc">{{ tool.description }}</div>
        </button>
      </div>
    </section>
  </div>
</template>
