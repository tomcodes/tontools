<script setup lang="ts">
import { ArrowRight, HeartPulse } from "lucide-vue-next";
import { onMounted } from "vue";
import { KIND_HINT, KIND_LABEL, KIND_NOTE, useHealthStore, type FindingGroup } from "../stores/health";
import { useCardStore } from "../stores/card";
import NoCard from "../components/NoCard.vue";
import InfoHint from "../components/InfoHint.vue";
import SearchField from "../components/SearchField.vue";
import { formatBytes } from "../format";
import type { Issue, IssueKind } from "../types";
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
};

const SEVERITY_CLASS: Record<string, string> = { error: "text-bad", warning: "text-warn", info: "text-fg-dim" };
const DOT_CLASS: Record<string, string> = { error: "bg-bad", warning: "bg-warn", info: "bg-fg-dim" };

/** A group's name inside a project card, after its count. */
const PROJECT_LABEL: Partial<Record<IssueKind, [string, string]>> = {
  missing_project_sample: ["sample or wavetable missing", "samples or wavetables missing"],
  unplayed_missing_project_sample: ["missing sample or wavetable no track plays", "missing samples or wavetables no track plays"],
  unknown_project_sound: ["sound the project no longer holds", "sounds the project no longer holds"],
  missing_mapping_source: ["multi-sample source file gone", "multi-sample source files gone"],
  unreadable_project: ["problem reading the project", "problems reading the project"],
  incomplete_project: ["database with missing files", "databases with missing files"],
  unsupported_project: ["unknown project format", "unknown project formats"],
  unflushed_project_log: ["log of last changes that could not be read", "logs of last changes that could not be read"],
};
function projectLabel(g: FindingGroup) {
  const l = PROJECT_LABEL[g.kind];
  return l ? l[g.issues.length === 1 ? 0 : 1] : KIND_LABEL[g.kind];
}

/** Rows about a file (the others are about the project itself). */
const isFile = (i: Issue) => !["unknown_project_sound", "unreadable_project", "incomplete_project", "unsupported_project", "unflushed_project_log"].includes(i.kind);
const fileName = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const folderOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));
/** "A04 track 7 (Multi Player)" → "A04 track 7": the machine is in the tooltip. */
const shortPlace = (p: string) => p.replace(/ \([^)]*\)$/, "");

/** How `to` differs from `from`: only the folders that changed. */
function moveText(from: string, to: string): string {
  const a = from.split("/").slice(0, -1);
  const b = to.split("/").slice(0, -1);
  const same = (x: string, y: string) => x.toLowerCase() === y.toLowerCase();
  let pre = 0;
  while (pre < a.length && pre < b.length && same(a[pre], b[pre])) pre++;
  let suf = 0;
  while (suf < a.length - pre && suf < b.length - pre && same(a[a.length - 1 - suf], b[b.length - 1 - suf])) suf++;
  const oldMid = a.slice(pre, a.length - suf).join("/");
  const newMid = b.slice(pre, b.length - suf).join("/");
  if (!oldMid && !newMid) return `same folder, name spelled ${fileName(to)}`;
  if (!oldMid) return `moved into ${newMid}/`;
  if (!newMid) return `moved out of ${oldMid}/`;
  return `moved from ${oldMid}/ to ${newMid}/`;
}

/** The second column of a file row: where it went, or the folder it was expected in. */
function whereText(i: Issue): string {
  if (!i.found_at.length) return folderOf(i.path);
  const more = i.found_at.length > 1 ? ` (+${i.found_at.length - 1}${i.found_at.length === 5 ? " or more" : ""} other)` : "";
  return moveText(i.path, i.found_at[0]) + more;
}

function rowTitle(i: Issue): string {
  return [i.path, i.detail, ...i.places.map((p) => `on ${p}`), ...i.found_at.map((f) => `same name at ${f}`)].join("\n");
}

const bytesOf = (g: FindingGroup) => g.issues.reduce((n, i) => n + i.size, 0);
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
          <div class="panel flex flex-col gap-1.5">
            <div v-for="(line, n) in store.summary" :key="n" class="flex gap-2.5 items-baseline">
              <span class="w-2 h-2 rounded-full shrink-0 translate-y-[-1px]" :class="DOT_CLASS[line.severity]"></span>
              <span>{{ line.text }}</span>
            </div>
          </div>

          <div class="flex gap-2.5 items-center" v-if="store.report.issues.length || store.report.unused.length">
            <div class="flex-1">
              <SearchField v-model="store.query" clear-on-esc placeholder="Search by project, sample, preset, pattern…" />
            </div>
            <button v-if="store.projects.length + store.cardGroups.length > 1" @click="store.toggleAll()">
              {{ store.allOpen ? "Collapse all" : "Expand all" }}
            </button>
          </div>
          <div class="text-fg-dim" v-if="store.searching && !store.issues.length && !store.unusedShown.length">Nothing matches the search.</div>

          <!-- A. Projects, one card each -->
          <div v-for="p in store.projects" :key="p.key" class="panel flex flex-col gap-2">
            <div class="group flex gap-2.5 items-center cursor-pointer" @click="store.toggle(p.key)">
              <span :class="['text-[10px] uppercase tracking-[.06em] px-1.5 py-px rounded-[3px] bg-bg-3 w-16 text-center', SEVERITY_CLASS[p.severity]]">{{ p.severity }}</span>
              <span class="font-semibold group-hover:text-accent">{{ p.name }}</span>
              <span class="text-fg-dim text-[12px]" v-if="p.oldFormat">saved before firmware 1.5.0</span>
              <span class="flex-1"></span>
              <span class="text-fg-dim">{{ store.isOpen(p.key) ? "▾" : "▸" }}</span>
            </div>
            <template v-if="store.isOpen(p.key)">
              <div v-for="g in p.groups" :key="g.key" class="flex flex-col gap-1 pl-[74px]">
                <div class="flex gap-1.5 items-center">
                  <span :class="SEVERITY_CLASS[g.severity]">{{ g.issues.length }} {{ projectLabel(g) }}</span>
                  <span class="text-fg-dim" v-if="g.moved">· {{ g.moved === g.issues.length ? (g.moved === 1 ? "found" : "all found") : `${g.moved} found` }} elsewhere on the card</span>
                  <InfoHint v-if="KIND_NOTE[g.kind]" :text="KIND_NOTE[g.kind]!" />
                </div>
                <div class="text-fg-dim">{{ KIND_HINT[g.kind] }}</div>
                <div class="list-box max-h-80 tabular-nums">
                  <div
                    v-for="i in g.issues.slice(0, SHOWN)"
                    :key="`${i.path}\n${i.detail}`"
                    class="grid grid-cols-[minmax(0,2fr)_minmax(0,2fr)_minmax(0,1fr)] gap-x-3"
                    :title="rowTitle(i)"
                  >
                    <template v-if="isFile(i)">
                      <span class="truncate">{{ fileName(i.path) }}</span>
                      <span class="truncate" :class="i.found_at.length ? 'text-accent' : 'text-fg-dim'">{{ whereText(i) }}</span>
                    </template>
                    <span v-else class="truncate col-span-2">{{ i.detail }}</span>
                    <span class="truncate text-fg-dim text-right">{{ i.places.map(shortPlace).join(", ") }}</span>
                  </div>
                  <div class="text-fg-dim" v-if="g.issues.length > SHOWN">… and {{ g.issues.length - SHOWN }} more</div>
                </div>
              </div>
            </template>
          </div>

          <div class="panel flex flex-col gap-1.5" v-if="store.oldFormatProjects.length">
            <div class="flex gap-2.5 items-center">
              <span :class="['text-[10px] uppercase tracking-[.06em] px-1.5 py-px rounded-[3px] bg-bg-3 w-16 text-center', SEVERITY_CLASS.info]">info</span>
              <span class="flex-1">
                {{ store.oldFormatProjects.length === 1 ? "1 project" : `${store.oldFormatProjects.length} projects` }} saved before firmware 1.5.0
              </span>
              <button class="py-0.5 px-2 text-[12px] shrink-0" @click="openTool('sd_backup')">Back up…<ArrowRight class="icon" /></button>
            </div>
            <div class="pl-[74px] flex flex-col gap-1">
              <div class="text-fg-dim flex gap-1.5 items-center">
                <span>{{ KIND_HINT.old_format_project }}</span>
                <InfoHint :text="KIND_NOTE.old_format_project!" />
              </div>
              <ul class="list-disc pl-5">
                <li v-for="name in store.oldFormatProjects" :key="name">{{ name }}</li>
              </ul>
            </div>
          </div>

          <!-- Card files: presets, multi-samples, audio, junk -->
          <div class="panel flex flex-col gap-2.5" v-if="store.cardGroups.length">
            <h3>Card files</h3>
            <div v-for="g in store.cardGroups" :key="g.key" class="border-t border-bg-3 first-of-type:border-t-0 py-1.5">
              <div class="group flex gap-2.5 items-center cursor-pointer" @click="store.toggle(g.key)">
                <span :class="['text-[10px] uppercase tracking-[.06em] px-1.5 py-px rounded-[3px] bg-bg-3 w-16 text-center', SEVERITY_CLASS[g.severity]]">{{ g.severity }}</span>
                <span class="flex-1 group-hover:text-accent">
                  {{ KIND_LABEL[g.kind] }}
                  <span class="text-fg-dim" v-if="g.moved">· {{ g.moved }} found elsewhere on the card</span>
                </span>
                <span class="tabular-nums text-fg-dim">{{ g.issues.length }}<template v-if="bytesOf(g)"> · {{ formatBytes(bytesOf(g)) }}</template></span>
                <button v-if="FIX[g.kind]" class="py-0.5 px-2 text-[12px]" @click.stop="openTool(FIX[g.kind]!.tool)">
                  {{ FIX[g.kind]!.label }}<ArrowRight class="icon" />
                </button>
                <span class="text-fg-dim">{{ store.isOpen(g.key) ? "▾" : "▸" }}</span>
              </div>
              <template v-if="store.isOpen(g.key)">
                <div class="text-fg-dim mt-1 mb-1.5 ml-[74px] flex gap-1.5 items-center">
                  <span>{{ KIND_HINT[g.kind] }}</span>
                  <InfoHint v-if="KIND_NOTE[g.kind]" :text="KIND_NOTE[g.kind]!" />
                </div>
                <div class="list-box max-h-80 tabular-nums">
                  <div
                    v-for="i in g.issues.slice(0, SHOWN)"
                    :key="`${i.path}\n${i.detail}`"
                    class="grid grid-cols-[minmax(0,2fr)_minmax(0,2fr)_minmax(0,2fr)] gap-x-3"
                    :title="rowTitle(i)"
                  >
                    <span class="truncate">{{ fileName(i.path) }}</span>
                    <span class="truncate" :class="i.found_at.length ? 'text-accent' : 'text-fg-dim'">{{ whereText(i) }}</span>
                    <span class="truncate text-fg-dim text-right">{{ i.detail }}</span>
                  </div>
                  <div class="text-fg-dim" v-if="g.issues.length > SHOWN">… and {{ g.issues.length - SHOWN }} more</div>
                </div>
              </template>
            </div>
          </div>

          <!-- D. Unused audio: a summary, folded -->
          <div class="panel flex flex-col gap-2.5" v-if="store.report.unused.length">
            <div class="group flex gap-2.5 items-center cursor-pointer" @click="store.toggle('unused')">
              <h3 class="group-hover:text-accent">Unused audio</h3>
              <span class="flex-1 text-fg-dim tabular-nums">
                <template v-if="store.searching">{{ store.unusedShown.length }} of </template>{{ store.report.unused.length }} files ·
                {{ formatBytes(store.searching ? store.unusedBytes : store.report.unused_bytes) }}
              </span>
              <span class="text-fg-dim">{{ store.isOpen("unused") ? "▾" : "▸" }}</span>
            </div>
            <div class="text-fg-dim">
              Audio files under User that no project, multi-sample or preset uses. Not a problem: mostly sample libraries you browse from
              the Tonverk.
            </div>
            <div class="list-box max-h-120 tabular-nums" v-if="store.isOpen('unused') && store.unusedFolders.length">
              <template v-for="f in store.unusedFolders" :key="f.key">
                <div class="group grid grid-cols-[minmax(0,1fr)_auto_auto_1rem] gap-3 cursor-pointer" @click="store.toggle(f.key)" :title="f.folder">
                  <span class="truncate group-hover:text-accent">{{ f.folder }}</span>
                  <span class="text-fg-dim text-right">{{ f.files.length }} file{{ f.files.length > 1 ? "s" : "" }}</span>
                  <span class="text-right w-20">{{ formatBytes(f.bytes) }}</span>
                  <span class="text-fg-dim">{{ store.isOpen(f.key) ? "▾" : "▸" }}</span>
                </div>
                <template v-if="store.isOpen(f.key)">
                  <div v-for="u in f.files.slice(0, SHOWN)" :key="u.rel" class="grid grid-cols-[minmax(0,1fr)_auto] gap-3 pl-4 text-fg-dim" :title="u.rel">
                    <span class="truncate">{{ u.rel.slice(f.folder.length + 1) }}</span>
                    <span class="text-right">{{ formatBytes(u.size) }}</span>
                  </div>
                  <div class="text-fg-dim pl-4" v-if="f.files.length > SHOWN">… and {{ f.files.length - SHOWN }} more</div>
                </template>
              </template>
            </div>
          </div>
        </template>
        <div class="text-fg-dim" v-else-if="!store.checking && !store.error">Pick the card and run the check.</div>
      </div>
    </div>
  </div>
</template>
