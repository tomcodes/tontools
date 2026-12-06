<script setup lang="ts">
import { computed } from "vue";
import { PencilLine } from "lucide-vue-next";
import { TOOLS, TOOL_GROUPS, type Tool, type ToolId } from "../tools";
import { useCardStore } from "../stores/card";
import { useHealthStore } from "../stores/health";
import SdCardIcon from "../components/SdCardIcon.vue";

const emit = defineEmits<{ open: [id: ToolId] }>();
const card = useCardStore();
const health = useHealthStore();

/** On the Health Check entry: the outcome of the check the app runs by itself. */
const healthBadge = computed<{ text: string; cls: string } | null>(() => {
  const r = health.report;
  if (!r) return health.checking ? { text: "Checking…", cls: "text-fg-dim border-line" } : null;
  if (r.errors) return { text: `${r.errors} error${r.errors > 1 ? "s" : ""}`, cls: "text-bad border-bad" };
  if (r.warnings) return { text: `${r.warnings} warning${r.warnings > 1 ? "s" : ""}`, cls: "text-warn border-warn" };
  return { text: "All good", cls: "text-accent border-accent" };
});

// Planned tools stay in the registry (it is the roadmap) but are hidden from the dashboard for now.
// Flip to true to show them again as greyed-out "Coming soon" entries.
const SHOW_PLANNED = false;

// Experimental tools are shown to everyone, badged here and with a warning at the top of their screen (App.vue).
const shown = (t: Tool) => t.status === "available" || t.status === "experimental" || (t.status === "planned" && SHOW_PLANNED);
const byGroup = (group: string): Tool[] => TOOLS.filter((t) => t.group === group && shown(t));
const hint = (name: string) => TOOL_GROUPS.find((g) => g.name === name)?.hint ?? "";

/** Home in two parts on the same three columns: making sounds, then the SD card. Every column is a group,
 * its tools listed in registry order (the multi-sample steps in workflow order). */
const SECTIONS = [
  { title: "Create", columns: ["Multi-samples", "Drum kits"] },
  { title: "SD Card", columns: ["SD Card · Inspect", "SD Card · Fix", "SD Card · Backup"] },
];
const columnTitle = (name: string) => name.replace("SD Card · ", "");

/** A tool that writes to the card, while the card is write-protected: still opens, dimmed with the reason. */
const blocked = (tool: Tool) => !!tool.writes && card.readOnly;

function open(tool: Tool) {
  if (tool.status !== "planned") emit("open", tool.id);
}

const ENTRY =
  "group relative flex items-center justify-start gap-2.5 text-left px-3 py-2 rounded-lg bg-bg-2 border border-line hover:bg-bg-3 hover:border-accent disabled:opacity-55 disabled:hover:bg-bg-2 disabled:hover:border-line";
/** The full description, in a bubble under the entry after a short hover (native tooltips are unreliable here). */
const BUBBLE =
  "invisible opacity-0 group-hover:visible group-hover:opacity-100 group-hover:delay-500 transition-opacity absolute z-50 top-full left-0 mt-1.5 w-72 px-2.5 py-1.5 rounded-[4px] border border-line bg-bg-3 text-fg text-[12px] leading-snug font-normal text-left shadow-lg pointer-events-none";
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5 flex flex-col gap-7 max-w-[1180px]">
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

    <section v-for="section in SECTIONS" :key="section.title" class="flex flex-col gap-3">
      <h3 class="tracking-[.08em]">{{ section.title }}</h3>
      <div class="grid grid-cols-3 gap-4 items-start">
        <div v-for="col in section.columns.filter((c) => byGroup(c).length)" :key="col" class="flex flex-col gap-1.5 min-w-0">
          <div class="flex items-baseline gap-2 min-w-0 pb-1.5 mb-1 border-b border-line">
            <span class="text-fg text-[16px] font-semibold shrink-0">{{ columnTitle(col) }}</span>
            <PencilLine v-if="col === 'SD Card · Fix'" class="w-3.5 h-3.5 shrink-0 text-fg-dim self-center" />
            <span class="text-fg-dim text-[12px] truncate">{{ hint(col) }}</span>
          </div>
          <button
            v-for="tool in byGroup(col)"
            :key="tool.id"
            :class="[ENTRY, { 'opacity-55': blocked(tool) }]"
            :disabled="tool.status === 'planned'"
            @click="open(tool)"
          >
            <component :is="tool.icon" class="w-5 h-5 shrink-0" :class="tool.status === 'planned' ? 'text-fg-dim' : 'text-accent'" />
            <span class="flex flex-col min-w-0 flex-1">
              <span class="flex items-center gap-2 min-w-0">
                <span class="font-semibold truncate">{{ tool.title }}</span>
                <span v-if="tool.status === 'planned'" class="text-[10px] text-warn border border-warn rounded-full px-1.5 shrink-0">Coming soon</span>
                <span v-if="tool.status === 'experimental'" class="text-[10px] text-bad border border-bad rounded-full px-1.5 shrink-0">Experimental</span>
                <span v-if="tool.id === 'card_health' && healthBadge" class="text-[10px] border rounded-full px-1.5 shrink-0" :class="healthBadge.cls">{{ healthBadge.text }}</span>
              </span>
              <span class="text-[12px] leading-snug truncate" :class="blocked(tool) ? 'text-warn' : 'text-fg-dim'">
                {{ blocked(tool) ? "Card is write-protected" : (tool.short ?? tool.description) }}
              </span>
            </span>
            <span :class="BUBBLE">{{ tool.description }}</span>
          </button>
        </div>
      </div>
    </section>
  </div>
</template>
