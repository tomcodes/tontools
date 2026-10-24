<script setup lang="ts">
import { AudioWaveform, HeartPulse, ScanSearch, Square, Trash2 } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { ask } from "@tauri-apps/plugin-dialog";
import { KIND_HINT, KIND_LABEL, useHealthStore } from "../stores/health";
import { useCardStore } from "../stores/card";
import NoCard from "../components/NoCard.vue";
import { formatBytes } from "../format";
import type { IssueKind } from "../types";

const store = useHealthStore();
const card = useCardStore();
onMounted(store.detect);

const SHOWN = 300;

function toggle(kind: IssueKind) {
  store.openKind = store.openKind === kind ? null : kind;
}

async function deleteJunk() {
  const n = store.junkPaths.length;
  const ok = await ask(`Delete ${n} junk / .asd file(s) (${formatBytes(store.junkBytes)}) from the card?\n\nOnly files that still qualify as junk are removed; samples are never touched. This cannot be undone.`, {
    title: "Delete junk files",
    kind: "warning",
    okLabel: `Delete ${n} file(s)`,
    cancelLabel: "Cancel",
  });
  if (ok) await store.deleteJunk();
}

/** A card-relative path split for display: the file name on its own line, its folder below. */
const fileName = (rel: string) => rel.split("/").pop() ?? rel;
const folderOf = (rel: string) => rel.split("/").slice(0, -1).join("/");

const not48k = computed(() => store.report?.by_kind.find((k) => k.kind === "not48k")?.count ?? 0);
/** Files left as they are, counted by reason (the text before any ": detail"). */
const skippedByReason = computed(() => {
  const counts = new Map<string, number>();
  for (const s of store.convertPlan?.skipped ?? []) {
    const reason = s.reason.split(":")[0];
    counts.set(reason, (counts.get(reason) ?? 0) + 1);
  }
  return [...counts.entries()];
});
const canConvert = computed(() => {
  const p = store.convertPlan;
  return !!p && p.candidates.length > 0 && p.enough_space && !p.read_only && !p.blockers.length;
});

async function convert() {
  const p = store.convertPlan;
  if (!p) return;
  const n = p.candidates.length;
  const ok = await ask(
    `Convert ${n} WAV file(s) (${formatBytes(p.total_bytes)}) to 48 kHz on the card?\n\n` +
      `1. Each file is converted into a work folder on the card (${formatBytes(p.needed_bytes)}); the originals are not touched.\n` +
      `2. Every copy is read back and checked.\n` +
      `3. Only then do the copies replace the originals, under the same names, and the work folder is deleted.\n\n` +
      `Channels and bit depth are kept. Metadata chunks (loop markers, cue points) are not carried over. ` +
      `Back up the card first: once the conversion succeeds, the originals are gone.`,
    { title: "Convert to 48 kHz", kind: "warning", okLabel: `Convert ${n} file(s)`, cancelLabel: "Cancel" },
  );
  if (ok) await store.startConvert();
}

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
            Reads every project, every .elmulti and every audio file header under User, and every preset (factory ones included). Nothing is written unless you delete junk below.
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

        <div class="panel flex flex-col gap-2.5" v-if="store.report && store.junkPaths.length">
          <h3>Clean up</h3>
          <div class="text-fg-dim">{{ store.junkPaths.length }} junk and .asd file(s), {{ formatBytes(store.junkBytes) }}. Do this with the card out of the Tonverk.</div>
          <div class="msg msg-warn" v-if="card.readOnly">The card is mounted read-only, nothing can be deleted. Unlock the SD card (the switch on its side) or remount the disk read-write, then check again.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button :disabled="card.readOnly" @click="deleteJunk"><Trash2 class="icon" />Delete junk files…</button>
          </div>
          <div class="msg" :class="store.deleteResult.failed ? 'msg-err' : 'msg-ok'" v-if="store.deleteResult">{{ store.deleteResult.text }}</div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.report && (not48k || store.convertResult)">
          <h3>Convert to 48 kHz</h3>
          <div class="text-fg-dim" v-if="not48k">
            {{ not48k }} WAV file(s) are not at 48 kHz. Those nothing uses (no project, .elmulti or preset) can be converted in
            place. The others and the wavetables are left as they are, so no project, preset or multi-sample ever changes.
          </div>

          <template v-if="store.converting">
            <div class="progress"><div class="bar" :style="{ width: store.convertPercent + '%' }"></div></div>
            <div class="text-fg-dim tabular-nums">
              <template v-if="store.convertProgress">
                {{ store.convertProgress.phase }}<template v-if="store.convertProgress.total">: {{ store.convertProgress.done }} / {{ store.convertProgress.total }} · {{ store.convertPercent }}%</template>
              </template>
              <template v-else>Preparing…</template>
            </div>
            <div class="flex flex-col gap-0.5 min-w-0" v-if="store.convertProgress?.file" :title="store.convertProgress.file">
              <span class="break-all">{{ fileName(store.convertProgress.file) }}</span>
              <span class="text-fg-dim text-[12px] break-all">{{ folderOf(store.convertProgress.file) }}</span>
            </div>
            <div class="flex gap-2.5 items-center">
              <button
                :disabled="!['Converting', 'Checking the copies'].includes(store.convertProgress?.phase ?? 'Converting')"
                title="Possible until the originals start being replaced; the card is then left as it was"
                @click="store.cancelConvert()"
              >
                <Square class="icon" />Cancel
              </button>
            </div>
          </template>

          <template v-else-if="store.convertPlan">
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
              <span class="text-fg-dim">To convert</span><span>{{ store.convertPlan.candidates.length }} · {{ formatBytes(store.convertPlan.total_bytes) }}</span>
              <span class="text-fg-dim">Left as is</span><span>{{ store.convertPlan.skipped.length }}</span>
              <span class="text-fg-dim">Space needed</span>
              <span :class="{ 'text-bad': !store.convertPlan.enough_space }">
                {{ formatBytes(store.convertPlan.needed_bytes) }}<template v-if="store.convertPlan.available_bytes !== null"> · {{ formatBytes(store.convertPlan.available_bytes) }} free</template>
              </span>
            </div>
            <div class="text-fg-dim" v-for="[reason, n] in skippedByReason" :key="reason">{{ n }} {{ reason }}</div>
            <div class="msg msg-err" v-if="store.convertPlan.blockers.length">
              {{ store.convertPlan.blockers.length }} project(s), .elmulti or preset file(s) cannot be fully read (see Findings), so it is not
              certain which samples are unused. Fix them first.
            </div>
            <div class="msg msg-warn" v-if="store.convertPlan.read_only">The card is mounted read-only. Unlock the SD card (the switch on its side) or remount the disk read-write, then check again.</div>
            <div class="msg msg-err" v-if="!store.convertPlan.enough_space">Not enough free space on the card for the converted copies. Free some space, then prepare again.</div>
            <div class="flex gap-2.5 items-center mt-2.5">
              <button class="primary" :disabled="!canConvert" @click="convert"><AudioWaveform class="icon" />Convert {{ store.convertPlan.candidates.length }} file(s)…</button>
            </div>
          </template>

          <div class="flex gap-2.5 items-center mt-2.5" v-else-if="not48k">
            <button :disabled="store.planning || store.checking" @click="store.prepareConvert()">
              <ScanSearch class="icon" />{{ store.planning ? "Preparing…" : "Prepare conversion…" }}
            </button>
          </div>

          <template v-if="store.convertResult">
            <div class="msg msg-warn" v-if="store.convertResult.cancelled">Cancelled before any original was replaced: the card is as it was.</div>
            <div class="msg msg-ok" v-else-if="store.convertResult.converted">
              {{ store.convertResult.converted }} file(s) converted to 48 kHz ({{ formatBytes(store.convertResult.bytes_before) }} → {{ formatBytes(store.convertResult.bytes_after) }}).
            </div>
            <div class="msg msg-warn" v-if="store.convertResult.failed.length">
              {{ store.convertResult.failed.length }} file(s) left untouched: {{ store.convertResult.failed[0].rel }}: {{ store.convertResult.failed[0].reason }}<template v-if="store.convertResult.failed.length > 1"> (and {{ store.convertResult.failed.length - 1 }} more)</template>
            </div>
            <div class="msg msg-err" v-if="store.convertResult.originals_kept_in">Some files could not be swapped in. The originals moved so far are kept in {{ store.convertResult.originals_kept_in }}.</div>
          </template>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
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
            <h3>Findings</h3>
            <div class="text-fg-dim" v-if="!store.report.by_kind.length">Nothing to report: every reference resolves and the card is clean.</div>
            <div v-for="k in store.report.by_kind" :key="k.kind" class="border-t border-bg-3 first-of-type:border-t-0 py-1.5">
              <div class="group flex gap-2.5 items-center cursor-pointer" @click="toggle(k.kind)">
                <span class="text-[10px] uppercase tracking-[.06em] px-1.5 py-px rounded-[3px] bg-bg-3 w-16 text-center" :class="SEVERITY_CLASS[k.severity]">{{ k.severity }}</span>
                <span class="flex-1 group-hover:text-accent">{{ KIND_LABEL[k.kind] }}</span>
                <span class="tabular-nums text-fg-dim">{{ k.count }}<template v-if="k.bytes"> · {{ formatBytes(k.bytes) }}</template></span>
                <span class="text-fg-dim">{{ store.openKind === k.kind ? "▾" : "▸" }}</span>
              </div>
              <template v-if="store.openKind === k.kind">
                <div class="text-fg-dim mt-1 mb-1.5 ml-[74px]">{{ KIND_HINT[k.kind] }}</div>
                <div class="list-box max-h-80 tabular-nums">
                  <div v-for="i in store.issuesOf(k.kind).slice(0, SHOWN)" :key="i.path" class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-3" :title="`${i.path}\n${i.detail}`">
                    <span class="truncate">{{ i.path }}</span>
                    <span class="text-fg-dim truncate text-right">{{ i.detail }}</span>
                  </div>
                  <div class="text-fg-dim" v-if="k.count > SHOWN">… and {{ k.count - SHOWN }} more</div>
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
            <div class="list-box max-h-80 tabular-nums" v-if="store.report.unused.length">
              <div v-for="u in store.report.unused.slice(0, SHOWN)" :key="u.rel" class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-3" :title="u.rel">
                <span class="truncate">{{ u.rel }}</span>
                <span class="text-fg-dim text-right">{{ formatBytes(u.size) }}</span>
              </div>
              <div class="text-fg-dim" v-if="store.report.unused.length > SHOWN">… and {{ store.report.unused.length - SHOWN }} more</div>
            </div>
            <div class="text-fg-dim" v-else>Every audio file is referenced by a project or a multi-sample.</div>
          </div>
        </template>
        <div class="text-fg-dim" v-else-if="!store.checking && !store.error">Pick the card and run the check.</div>
      </div>
    </div>
  </div>
</template>
