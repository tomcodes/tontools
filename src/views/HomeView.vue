<script setup lang="ts">
import { TOOLS, TOOL_GROUPS, type Tool, type ToolId } from "../tools";

const emit = defineEmits<{ open: [id: ToolId] }>();

// Planned tools stay in the registry (it is the roadmap) but are hidden from the dashboard for now.
// Flip to true to show them again as greyed-out "Coming soon" cards.
const SHOW_PLANNED = false;

const byGroup = (group: string): Tool[] =>
  TOOLS.filter((t) => t.group === group && (SHOW_PLANNED || t.status === "available"));
const groups = TOOL_GROUPS.filter((g) => byGroup(g).length > 0);

function open(tool: Tool) {
  if (tool.status === "available") emit("open", tool.id);
}
</script>

<template>
  <div class="screen home">
    <div class="home-intro">
      <h2>Tontools</h2>
      <div class="dim">A toolbox for the Elektron Tonverk.</div>
    </div>

    <section v-for="group in groups" :key="group" class="home-group">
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
            <component :is="tool.icon" class="tool-icon" />
            <span class="tool-title">{{ tool.title }}</span>
            <span v-if="tool.status === 'planned'" class="tool-badge">Coming soon</span>
          </div>
          <div class="tool-desc">{{ tool.description }}</div>
        </button>
      </div>
    </section>
  </div>
</template>
