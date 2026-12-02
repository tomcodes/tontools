<script setup lang="ts">
import { AudioWaveform, RefreshCw, Square } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { ask } from "@tauri-apps/plugin-dialog";
import { useConvertStore } from "../stores/convert";
import NoCard from "../components/NoCard.vue";
import { formatBytes } from "../format";

const store = useConvertStore();
onMounted(store.detect);

const SHOWN = 500;

/** A card-relative path split for display: the file name on its own line, its folder below. */
const fileName = (rel: string) => rel.split("/").pop() ?? rel;
const folderOf = (rel: string) => rel.split("/").slice(0, -1).join("/");

/** Files left as they are, counted by reason (the text before any ": detail"). */
const skippedByReason = computed(() => {
  const counts = new Map<string, number>();
  for (const s of store.plan?.skipped ?? []) {
    const reason = s.reason.split(":")[0];
    counts.set(reason, (counts.get(reason) ?? 0) + 1);
  }
  return [...counts.entries()];
});

async function convert() {
  const p = store.plan;
  if (!p) return;
  const n = p.candidates.length;
  const ok = await ask(
    `Convert ${n} WAV file(s) (${formatBytes(p.total_bytes)}) to 48 kHz on the card?\n\n` +
      `1. Each file is converted into a work folder on the card (${formatBytes(p.needed_bytes)}); the originals are not touched.\n` +
      `2. Every copy is read back and checked.\n` +
      `3. Only then do the copies replace the originals, under the same names, and the work folder is deleted.\n\n` +
      `Channels and bit depth are kept, and so is the metadata (loop points, cue markers, ACID, tags), its positions rescaled to 48 kHz. ` +
      `Back up the card first: once the conversion succeeds, the originals are gone.`,
    { title: "Convert to 48 kHz", kind: "warning", okLabel: `Convert ${n} file(s)`, cancelLabel: "Cancel" },
  );
  if (ok) await store.start();
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <NoCard v-if="!store.card" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <h3>Convert to 48 kHz</h3>
          <div class="text-fg-dim">
            The Tonverk prefers 48 kHz. The WAV files nothing on the card uses (no project, .elmulti or preset) are converted in place;
            used files and wavetables are left as they are, so no project, preset or multi-sample ever changes.
          </div>

          <template v-if="store.converting">
            <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
            <div class="text-fg-dim tabular-nums">
              <template v-if="store.progress">
                {{ store.progress.phase }}<template v-if="store.progress.total">: {{ store.progress.done }} / {{ store.progress.total }} · {{ store.percent }}%</template>
              </template>
              <template v-else>Preparing…</template>
            </div>
            <div class="flex flex-col gap-0.5 min-w-0" v-if="store.progress?.file" :title="store.progress.file">
              <span class="break-all">{{ fileName(store.progress.file) }}</span>
              <span class="text-fg-dim text-[12px] break-all">{{ folderOf(store.progress.file) }}</span>
            </div>
            <div class="flex gap-2.5 items-center">
              <button :disabled="!store.cancellable" title="Possible until the originals start being replaced; the card is then left as it was" @click="store.cancel()">
                <Square class="icon" />Cancel
              </button>
            </div>
          </template>

          <div class="text-fg-dim" v-else-if="store.planning">Looking at the card: what is used, what can be converted, how much room it needs…</div>

          <template v-else-if="store.plan">
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
              <span class="text-fg-dim">To convert</span><span>{{ store.plan.candidates.length }} · {{ formatBytes(store.plan.total_bytes) }}</span>
              <span class="text-fg-dim">Left as is</span><span>{{ store.plan.skipped.length }}</span>
              <span class="text-fg-dim">Space needed</span>
              <span :class="{ 'text-bad': !store.plan.enough_space }">
                {{ formatBytes(store.plan.needed_bytes) }}<template v-if="store.plan.available_bytes !== null"> · {{ formatBytes(store.plan.available_bytes) }} free</template>
              </span>
            </div>
            <div class="msg msg-err" v-if="store.plan.blockers.length">
              {{ store.plan.blockers.length }} project(s), .elmulti or preset file(s) cannot be fully read or are in a format Tontools does not know (first: {{ store.plan.blockers[0] }}), so it is not
              certain which samples are unused. Fix them first (see the Health Check).
            </div>
            <div class="msg msg-warn" v-if="store.plan.read_only">The card is mounted read-only. Unlock the SD card (the switch on its side) or remount the disk read-write, then refresh.</div>
            <div class="msg msg-err" v-if="!store.plan.enough_space">Not enough free space on the card for the converted copies. Free some space, then refresh.</div>
            <div class="flex gap-2.5 items-center mt-2.5">
              <button class="primary" :disabled="!store.canConvert" @click="convert"><AudioWaveform class="icon" />Convert {{ store.plan.candidates.length }} file(s)…</button>
              <button @click="store.prepare()"><RefreshCw class="icon" />Refresh</button>
            </div>
          </template>

          <div class="flex gap-2.5 items-center mt-2.5" v-else>
            <button @click="store.prepare()"><RefreshCw class="icon" />Look at the card</button>
          </div>

          <template v-if="store.result">
            <div class="msg msg-warn" v-if="store.result.cancelled">Cancelled before any original was replaced: the card is as it was.</div>
            <div class="msg msg-ok" v-else-if="store.result.converted">
              {{ store.result.converted }} file(s) converted to 48 kHz ({{ formatBytes(store.result.bytes_before) }} → {{ formatBytes(store.result.bytes_after) }}).
            </div>
            <div class="msg msg-warn" v-if="store.result.failed.length">
              {{ store.result.failed.length }} file(s) left untouched: {{ store.result.failed[0].rel }}: {{ store.result.failed[0].reason }}<template v-if="store.result.failed.length > 1"> (and {{ store.result.failed.length - 1 }} more)</template>
            </div>
            <div class="msg msg-err" v-if="store.result.originals_kept_in">Some files could not be swapped in. The originals moved so far are kept in {{ store.result.originals_kept_in }}.</div>
          </template>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <template v-if="store.plan && !store.converting">
          <div class="panel flex flex-col gap-2.5">
            <h3>To convert</h3>
            <div class="list-box max-h-[45vh] tabular-nums" v-if="store.plan.candidates.length">
              <div v-for="c in store.plan.candidates.slice(0, SHOWN)" :key="c.rel" class="grid grid-cols-[minmax(0,1fr)_auto_auto] gap-3" :title="c.rel">
                <span class="truncate">{{ c.rel }}</span>
                <span class="text-fg-dim">{{ c.sample_rate / 1000 }} kHz · {{ c.bits_per_sample }}-bit · {{ c.channels }} ch</span>
                <span class="text-fg-dim text-right w-20">{{ formatBytes(c.size) }}</span>
              </div>
              <div class="text-fg-dim" v-if="store.plan.candidates.length > SHOWN">… and {{ store.plan.candidates.length - SHOWN }} more</div>
            </div>
            <div class="text-fg-dim" v-else>Nothing to convert: every unused WAV file is already at 48 kHz.</div>
          </div>

          <div class="panel flex flex-col gap-2.5" v-if="store.plan.skipped.length">
            <h3>Left as is</h3>
            <div class="text-fg-dim" v-for="[reason, n] in skippedByReason" :key="reason">{{ n }} · {{ reason }}</div>
            <div class="list-box max-h-[35vh] tabular-nums">
              <div v-for="s in store.plan.skipped.slice(0, SHOWN)" :key="s.rel" class="grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-3" :title="`${s.rel}\n${s.reason}`">
                <span class="truncate">{{ s.rel }}</span>
                <span class="text-fg-dim truncate text-right">{{ s.reason }}</span>
              </div>
              <div class="text-fg-dim" v-if="store.plan.skipped.length > SHOWN">… and {{ store.plan.skipped.length - SHOWN }} more</div>
            </div>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
