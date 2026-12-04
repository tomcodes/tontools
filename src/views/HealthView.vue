<script setup lang="ts">
import { ArrowRight, HeartPulse, Search } from "lucide-vue-next";
import { onMounted } from "vue";
import { KIND_HINT, KIND_LABEL, useHealthStore } from "../stores/health";
import { useCardStore } from "../stores/card";
import NoCard from "../components/NoCard.vue";
import { formatBytes } from "../format";
import type { IssueKind } from "../types";
import type { ToolId } from "../tools";
import { openTool } from "../nav";

const store = useHealthStore();
const card = useCardStore();
onMounted(store.detect);

const SHOWN = 300;


/** The tool that fixes a kind of finding, linked from its row. */
const FIX: Partial<Record<IssueKind, { tool: ToolId; label: string }>> = {
  junk_file: { tool: "clean_up", label: "Clean up…" },
  asd_file: { tool: "clean_up", label: "Clean up…" },
  not48k: { tool: "convert_48k", label: "Convert…" },
  old_format_project: { tool: "sd_backup", label: "Back up…" },
};

const SEVERITY_CLASS: Record<string, string> = { error: "text-bad", warning: "text-warn", info: "text-fg-dim" };
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <NoCard v-if="!store.card" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <h3>Check</h3>
          <div class="truncate" :title="store.card">{{ card.label }} <span class="text-fg-dim tabular-nums">{{ store.card }}</span></div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.card || store.checking" @click="store.check()">
              <HeartPulse class="icon" />
              {{ store.checking ? "Checking…" : store.report ? "Check again" : "Check card" }}
            </button>
          </div>
          <div class="text-fg-dim">
            Reads every project, every .elmulti and every audio file header under User, and every preset (factory ones included). Read only: nothing on the card is changed. Each finding that can be fixed links to the tool that fixes it.
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.report">
          <h3>Scanned</h3>
          <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]">
            <span class="text-fg-dim">Projects</span><span class="tabular-nums">{{ store.report.projects }}</span>
            <span class="text-fg-dim">Multi-samples</span><span class="tabular-nums">{{ store.report.elmultis }}</span>
            <span class="text-fg-dim">Presets</span><span class="tabular-nums">{{ store.report.presets }}</span>
            <span class="text-fg-dim">Audio files</span><span class="tabular-nums">{{ store.report.audio_files }}</span>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="msg msg-warn flex items-center gap-2.5" v-if="store.stale && !store.checking">
          <span class="flex-1">The card changed since this check (Clean Up or Convert to 48 kHz). Check again to update the findings.</span>
          <button @click="store.check()"><HeartPulse class="icon" />Check again</button>
        </div>
        <div class="panel flex flex-col gap-2.5" v-if="store.checking">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums">
            <template v-if="store.progress">
              {{ store.progress.phase }}<template v-if="store.progress.total">: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template>
            </template>
            <template v-else>Starting…</template>
          </div>
        </div>

        <template v-if="store.report">
          <div class="grid grid-cols-3 gap-3">
            <div class="stat">
              <div class="stat-value" :class="{ 'text-bad': store.report.errors }">{{ store.report.errors }}</div>
              <div class="stat-label">errors</div>
            </div>
            <div class="stat">
              <div class="stat-value" :class="{ 'text-warn': store.report.warnings }">{{ store.report.warnings }}</div>
              <div class="stat-label">warnings</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ store.report.unused.length }}</div>
              <div class="stat-label">unused audio files ({{ formatBytes(store.report.unused_bytes) }})</div>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <div class="flex items-center gap-2.5">
              <h3 class="flex-1">Findings</h3>
              <button v-if="store.kinds.length > 1" class="py-0.5 px-2 text-[12px]" @click="store.toggleAll()">
                {{ store.allOpen ? "Collapse all" : "Expand all" }}
              </button>
            </div>
            <div class="relative" v-if="store.report.by_kind.length || store.report.unused.length">
              <Search class="icon absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-dim" />
              <input v-model="store.query" class="w-full pl-8" placeholder="Search by project, sample, preset, pattern…" @keydown.esc="store.query = ''" />
            </div>
            <div class="text-fg-dim" v-if="!store.report.by_kind.length">Nothing to report: every reference resolves and the card is clean.</div>
            <div class="text-fg-dim" v-else-if="!store.kinds.length">No finding matches the search.</div>
            <div v-for="k in store.kinds" :key="k.kind" class="border-t border-bg-3 first-of-type:border-t-0 py-1.5">
              <div class="group flex gap-2.5 items-center cursor-pointer" @click="store.toggle(k.kind)">
                <span class="text-[10px] uppercase tracking-[.06em] px-1.5 py-px rounded-[3px] bg-bg-3 w-16 text-center" :class="SEVERITY_CLASS[k.severity]">{{ k.severity }}</span>
                <span class="flex-1 group-hover:text-accent">{{ KIND_LABEL[k.kind] }}</span>
                <span class="tabular-nums text-fg-dim">
                  <template v-if="store.searching">{{ store.issuesOf(k.kind).length }} of </template>{{ k.count }}<template v-if="k.bytes && !store.searching"> · {{ formatBytes(k.bytes) }}</template>
                </span>
                <button v-if="FIX[k.kind]" class="py-0.5 px-2 text-[12px]" @click.stop="openTool(FIX[k.kind]!.tool)">
                  {{ FIX[k.kind]!.label }}<ArrowRight class="icon" />
                </button>
                <span class="text-fg-dim">{{ store.isOpen(k.kind) ? "▾" : "▸" }}</span>
              </div>
              <template v-if="store.isOpen(k.kind)">
                <div class="text-fg-dim mt-1 mb-1.5 ml-[74px]">{{ KIND_HINT[k.kind] }}</div>
                <div class="list-box max-h-80 tabular-nums">
                  <div
                    v-for="i in store.issuesOf(k.kind).slice(0, SHOWN)"
                    :key="`${i.path}\n${i.detail}`"
                    class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-x-3"
                    :title="[i.path, i.detail, ...i.places, ...i.found_at.map((f) => `same name at ${f}`)].join('\n')"
                  >
                    <span class="truncate">{{ i.path }}</span>
                    <span class="text-fg-dim truncate text-right">{{ i.detail }}</span>
                    <span v-if="i.places.length" class="col-span-2 text-fg-dim truncate pl-3 mb-0.5">on {{ i.places.join(", ") }}</span>
                    <span v-if="i.found_at.length" class="col-span-2 text-fg-dim truncate pl-3 mb-0.5">
                      same name at {{ i.found_at[0] }}<template v-if="i.found_at.length > 1"> (and {{ i.found_at.length - 1 }}{{ i.found_at.length === 5 ? "+" : "" }} other place{{ i.found_at.length > 2 ? "s" : "" }})</template>
                    </span>
                  </div>
                  <div class="text-fg-dim" v-if="store.issuesOf(k.kind).length > SHOWN">… and {{ store.issuesOf(k.kind).length - SHOWN }} more</div>
                </div>
              </template>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>Unused audio</h3>
            <div class="text-fg-dim">
              Audio files under User that no project, .elmulti or preset references, largest first. Not junk: a sample library
              you browse from the Tonverk is "unused" until a project loads something from it.
            </div>
            <div class="text-fg-dim tabular-nums" v-if="store.searching && store.report.unused.length">
              {{ store.unusedShown.length }} of {{ store.report.unused.length }} match the search.
            </div>
            <div class="list-box max-h-80 tabular-nums" v-if="store.unusedShown.length">
              <div v-for="u in store.unusedShown.slice(0, SHOWN)" :key="u.rel" class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-3" :title="u.rel">
                <span class="truncate">{{ u.rel }}</span>
                <span class="text-fg-dim text-right">{{ formatBytes(u.size) }}</span>
              </div>
              <div class="text-fg-dim" v-if="store.unusedShown.length > SHOWN">… and {{ store.unusedShown.length - SHOWN }} more</div>
            </div>
            <div class="text-fg-dim" v-else-if="!store.report.unused.length">Every audio file is referenced by a project or a multi-sample.</div>
          </div>
        </template>
        <div class="text-fg-dim" v-else-if="!store.checking && !store.error">Pick the card and run the check.</div>
      </div>
    </div>
  </div>
</template>
