<script setup lang="ts">
/** The sample slot shown in Edit: its waveform with the loop (LoopWaveform), the loop fields, Find Loop. */
import { AudioLines, Layers, LoaderCircle, Play, Repeat, Repeat2, Square } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { ask } from "@tauri-apps/plugin-dialog";
import type { SampleSlot, WavInfo } from "../types";
import { useEditStore } from "../stores/edit";
import { noteName } from "../format";
import LoopWaveform from "./LoopWaveform.vue";
import LoopSearchOptions from "./LoopSearchOptions.vue";

const props = defineProps<{ slot: SampleSlot }>();
const store = useEditStore();
const info = ref<WavInfo | null>(null);
const missing = ref(false);

watch(
  () => props.slot.sample,
  async () => {
    info.value = null;
    missing.value = false;
    info.value = await store.infoFor(props.slot);
    missing.value = !info.value;
  },
  { immediate: true },
);

function setMode(mode: "Forward" | "Off") {
  props.slot["loop-mode"] = mode;
  if (mode === "Forward" && info.value) {
    // A loop to start from: the middle half of the sample.
    const end = props.slot["trim-end"] ?? info.value.frames;
    props.slot["loop-start"] ??= Math.round(end / 2);
    props.slot["loop-end"] ??= Math.round((end * 3) / 4);
    props.slot["loop-crossfade"] ??= 0;
  }
  store.markManual(props.slot);
}
function setNum(key: "loop-start" | "loop-end" | "loop-crossfade", raw: string) {
  const v = raw === "" ? undefined : Math.max(0, Math.round(Number(raw)));
  if (v === undefined) delete props.slot[key];
  else props.slot[key] = v;
  store.markManual(props.slot);
}
function setKeep(v: boolean) {
  props.slot["keep-looping-on-release"] = v;
  store.markManual(props.slot);
}

/** Find Loop on this slot, and what it found (undefined: not run yet; null: no held part). */
const finding = ref(false);
const findError = ref<string | null>(null);
const result = computed(() => store.resultOf(props.slot));
const QUALITY = {
  good: { text: "Good loop.", cls: "text-accent" },
  fair: { text: "Fair loop, crossfaded: check it by ear.", cls: "text-warn" },
  poor: { text: "Poor loop: check it by ear, or move it by hand.", cls: "text-bad" },
} as const;
async function findLoop() {
  finding.value = true;
  findError.value = null;
  try {
    await store.findLoop(props.slot);
  } catch (e) {
    findError.value = String(e);
  } finally {
    finding.value = false;
  }
}
/** Apply this loop to the other slots of the key zone, or to every slot, and how it went. */
const applying = ref<"zone" | "all" | null>(null);
const applied = ref<string | null>(null);
const zoneName = computed(() => (store.zone ? noteName(store.zone.pitch) : "this key zone"));
const zoneTargets = computed(() => store.loopTargets("zone").length);
const allTargets = computed(() => store.loopTargets("all").length);
async function applyTo(scope: "zone" | "all") {
  let keepManual = false;
  if (scope === "all") {
    const hand = store.loopTargets("all").filter((t) => store.isManual(t)).length;
    const replace = await ask(
      `Replace the loop of the ${allTargets.value} other sample slot(s) with this one? Each point is moved onto the nearest zero crossing of their sample.` +
        (hand ? `\n\n${hand} of them were set by hand.` : ""),
      { title: "Copy this loop to every slot", okLabel: "Copy", cancelLabel: "Cancel" },
    );
    if (!replace) return;
    if (hand) keepManual = !(await ask(`Also replace the ${hand} loop(s) you set by hand?`, { title: "Loops set by hand", okLabel: "Replace them too", cancelLabel: "Keep them" }));
  }
  applying.value = scope;
  applied.value = null;
  try {
    const r = await store.applyLoopTo(scope, keepManual);
    const parts = [`Copied to ${r.applied} slot(s)`];
    if (r.poor) parts.push(`${r.poor} poor match(es): listen to the red cells`);
    if (r.skipped) parts.push(`${r.skipped} left as they were (sample too short or unreadable)`);
    applied.value = parts.join(" · ") + ".";
  } finally {
    applying.value = null;
  }
}
watch(() => props.slot, () => (applied.value = null));
/** Why the loop cannot be carried over, or null. */
const applyBlocked = computed(() =>
  props.slot["loop-mode"] !== "Forward"
    ? "Set a loop on this slot first (Loop Mode Forward, or Find Loop)."
    : !allTargets.value
      ? "This multi-sample has a single sample slot."
      : null,
);

const ms = (frames: number | undefined) => (info.value && frames !== undefined ? `${((frames / info.value.sample_rate) * 1000).toFixed(0)} ms` : "");
const loopLen = computed(() => (props.slot["loop-end"] ?? 0) - (props.slot["loop-start"] ?? 0));
</script>

<template>
  <div class="flex flex-col gap-2.5">
    <div class="flex gap-2.5 items-center">
      <span class="flex-1 truncate tabular-nums" :title="store.samplePath(slot)">{{ slot.sample }}</span>
      <span class="text-fg-dim tabular-nums" v-if="info">{{ info.duration_secs.toFixed(2) }} s · {{ info.sample_rate / 1000 }} kHz</span>
      <span class="text-bad" v-else-if="missing">file not found</span>
      <button class="px-2" :disabled="!info" @click="store.play(slot)" title="Play the sample as recorded"><Play class="icon" />Play</button>
      <button class="px-2" :disabled="!info || slot['loop-mode'] !== 'Forward'" @click="store.playHeld(slot)" title="A note held 4 s from its start, with this loop">
        <AudioLines class="icon" />Hear the loop
      </button>
      <button
        class="px-2"
        :class="{ primary: store.loopPoint?.slot === slot }"
        :disabled="!info || slot['loop-mode'] !== 'Forward'"
        @click="store.loopPoint?.slot === slot ? store.stopLoopPoint() : store.hearLoopPoint(slot)"
        title="Only the join, over and over: 2 s before the loop end, the wrap, 2 s after the loop start (Space)"
      >
        <template v-if="store.loopPoint?.slot === slot"><Square class="icon" />Stop</template>
        <template v-else><Repeat2 class="icon" />Loop point</template>
      </button>
    </div>

    <div class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-2 items-center border border-line rounded-lg px-3 py-2.5" v-if="info">
      <span class="text-fg-dim text-[12px] uppercase tracking-[.06em]">Find</span>
      <div class="flex gap-2.5 items-center flex-wrap">
        <button :disabled="finding || !!store.findingLoops" @click="findLoop">
          <LoaderCircle v-if="finding" class="icon animate-spin" /><Repeat v-else class="icon" />Find a loop in this sample
        </button>
        <LoopSearchOptions />
        <span v-if="findError" class="text-bad text-[12px]">{{ findError }}</span>
        <span v-else-if="result" class="text-[12px]" :class="QUALITY[result.quality].cls">{{ QUALITY[result.quality].text }}</span>
        <span v-else-if="result === null" class="text-fg-dim text-[12px]">No held part (a one-shot, or a sound that fades): left as it is.</span>
        <span v-else class="text-fg-dim text-[12px]">Replaces this slot's loop with the best one found in its held part.</span>
      </div>

      <span class="text-fg-dim text-[12px] uppercase tracking-[.06em]">Copy</span>
      <div class="flex gap-2.5 items-center flex-wrap">
        <button :disabled="!!applying || !!applyBlocked || !zoneTargets" @click="applyTo('zone')" title="The same note at other velocities">
          <LoaderCircle v-if="applying === 'zone'" class="icon animate-spin" /><Layers v-else class="icon" />
          <template v-if="zoneTargets">This loop to the {{ zoneTargets }} other layer(s) of {{ zoneName }}</template>
          <template v-else>{{ zoneName }} has no other layer</template>
        </button>
        <button :disabled="!!applying || !!applyBlocked" @click="applyTo('all')" title="Every other sample slot of the multi-sample">
          <LoaderCircle v-if="applying === 'all'" class="icon animate-spin" /><Layers v-else class="icon" />This loop to all {{ allTargets }} other slot(s)
        </button>
      </div>
      <span></span>
      <span class="text-[12px]" :class="applyBlocked ? 'text-warn' : 'text-fg-dim'">
        <template v-if="applyBlocked">{{ applyBlocked }}</template>
        <template v-else-if="applied">{{ applied }}</template>
        <template v-else>Start, end and crossfade are copied, each point moved onto the nearest zero crossing of the other sample; the grid colours show how well it fits.</template>
      </span>
    </div>
    <LoopWaveform v-if="info" :slot="slot" :path="store.samplePath(slot)" :cursors="store.cursors" @change="store.markManual(slot)" />

    <div class="flex gap-3.5 items-center flex-wrap text-fg-dim [&_input[type=number]]:w-[96px] [&_input]:ml-1 [&_select]:ml-1">
      <label>Loop Mode
        <select :value="slot['loop-mode'] ?? 'Off'" @change="setMode(($event.target as HTMLSelectElement).value as 'Forward' | 'Off')">
          <option value="Off">Off</option>
          <option value="Forward">Forward</option>
        </select>
      </label>
      <template v-if="slot['loop-mode'] === 'Forward'">
        <label>Loop Start <input type="number" min="0" :max="info?.frames" :value="slot['loop-start'] ?? ''" @change="setNum('loop-start', ($event.target as HTMLInputElement).value)" /></label>
        <label>Loop End <input type="number" min="0" :max="info?.frames" :value="slot['loop-end'] ?? ''" @change="setNum('loop-end', ($event.target as HTMLInputElement).value)" /></label>
        <label>Loop Crossfade <input type="number" min="0" :value="slot['loop-crossfade'] ?? ''" @change="setNum('loop-crossfade', ($event.target as HTMLInputElement).value)" /></label>
        <label class="flex items-center gap-1.5"><input type="checkbox" class="ml-0" :checked="slot['keep-looping-on-release'] ?? false" @change="setKeep(($event.target as HTMLInputElement).checked)" /> Keep Looping On Release</label>
        <span class="tabular-nums text-[12px]">loop {{ ms(loopLen) }}<template v-if="slot['loop-crossfade']">, crossfade {{ ms(slot["loop-crossfade"]) }}</template></span>
      </template>
    </div>

  </div>
</template>
