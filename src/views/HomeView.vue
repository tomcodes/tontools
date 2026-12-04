<script setup lang="ts">
import { PencilLine } from "lucide-vue-next";
import { TOOLS, TOOL_GROUPS, type Tool, type ToolId } from "../tools";
import { useCardStore } from "../stores/card";
import SdCardIcon from "../components/SdCardIcon.vue";
import { showExperimental } from "../experimental";

const emit = defineEmits<{ open: [id: ToolId] }>();
const card = useCardStore();

// Planned tools stay in the registry (it is the roadmap) but are hidden from the dashboard for now.
// Flip to true to show them again as greyed-out "Coming soon" cards.
const SHOW_PLANNED = false;

// Experimental tools (built, not yet checked on the device) only show in a development build or once unlocked.
const shown = (t: Tool) => t.status === "available" || (t.status === "experimental" && showExperimental()) || (t.status === "planned" && SHOW_PLANNED);
const byGroup = (group: string): Tool[] => TOOLS.filter((t) => t.group === group && shown(t));
const groups = TOOL_GROUPS.filter((g) => byGroup(g.name).length > 0);

/** A tool that writes to the card, while the card is write-protected: still opens, dimmed with the reason. */
const blocked = (tool: Tool) => !!tool.writes && card.readOnly;

function open(tool: Tool) {
  if (tool.status !== "planned") emit("open", tool.id);
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5 flex flex-col gap-7 max-w-[980px]">
    <div>
      <h2 class="text-[22px] tracking-[.04em] mb-1">Tontools</h2>
      <div class="text-fg-dim">A toolbox for the Elektron Tonverk.</div>
      <div class="flex items-center gap-1.5 text-fg-dim mt-3 min-w-0">
        <SdCardIcon class="icon" :class="card.root ? 'text-accent' : 'text-warn'" />
        <template v-if="card.root">
          <span class="text-fg">{{ card.label }}</span><span class="tabular-nums truncate" :title="card.root">{{ card.root }}</span>
          <span v-if="card.readOnly" class="text-warn shrink-0">· write-protected</span>
        </template>
        <template v-else>No SD card selected: the card tools need one. Pick it in the top bar.</template>
      </div>
    </div>

    <section v-for="group in groups" :key="group.name">
      <h3 class="tracking-[.08em] mb-0.5">{{ group.name }}</h3>
      <div class="text-fg-dim text-[13px] mb-2.5">{{ group.hint }}</div>
      <div class="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3">
        <button
          v-for="tool in byGroup(group.name)"
          :key="tool.id"
          class="flex flex-col items-stretch justify-start gap-2 text-left px-4 py-3.5 rounded-lg bg-bg-2 border border-line hover:bg-bg-3 hover:border-accent disabled:opacity-55 disabled:hover:bg-bg-2 disabled:hover:border-line"
          :class="{ 'opacity-55': blocked(tool) }"
          :disabled="tool.status === 'planned'"
          :title="blocked(tool) ? 'The card is write-protected: this tool cannot change it' : undefined"
          @click="open(tool)"
        >
          <div class="flex items-center gap-2">
            <component :is="tool.icon" class="w-5 h-5 shrink-0" :class="tool.status === 'planned' ? 'text-fg-dim' : 'text-accent'" />
            <span class="font-semibold text-[15px] flex-1">{{ tool.title }}</span>
            <span v-if="tool.step" class="text-[11px] text-fg-dim border border-line rounded-full px-2 py-px tabular-nums">Step {{ tool.step }}</span>
            <span v-if="tool.status === 'planned'" class="text-[11px] text-warn border border-warn rounded-full px-2 py-px">Coming soon</span>
            <span v-if="tool.status === 'experimental'" class="text-[11px] text-bad border border-bad rounded-full px-2 py-px">Experimental</span>
          </div>
          <div class="text-fg-dim text-[13px] leading-[1.4]">{{ tool.description }}</div>
          <div v-if="tool.writes" class="flex items-center gap-1.5 text-[12px]" :class="blocked(tool) ? 'text-warn' : 'text-fg-dim'">
            <PencilLine class="w-3.5 h-3.5 shrink-0" />{{ blocked(tool) ? "Card is write-protected" : "Writes to the card" }}
          </div>
        </button>
      </div>
    </section>
  </div>
</template>
