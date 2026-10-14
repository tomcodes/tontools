<script setup lang="ts">
import { FileMusic, Scissors } from "lucide-vue-next";
import { open } from "@tauri-apps/plugin-dialog";
import { useSliceStore } from "../stores/slice";
import { useGenerateStore } from "../stores/generate";
import DropZone from "../components/DropZone.vue";
import SlotGrid from "../components/SlotGrid.vue";
import { formatDuration } from "../format";

const store = useSliceStore();
const gen = useGenerateStore();

async function pickDirAndSlice() {
  const dir = await open({ directory: true, title: "Parent folder (a subfolder named after the multi-sample will be created)" });
  if (typeof dir === "string") await store.start(dir);
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-90 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>Plan</h3>
          <DropZone label="plan.json" :extensions="['json']" @file="store.loadPlan" />
          <div class="flex gap-2.5 items-center" v-if="gen.plan && !store.plan">
            <button @click="store.usePlan(gen.plan!)"><FileMusic class="icon" />Use the plan from the Generate screen</button>
          </div>
          <div v-if="store.plan" class="text-fg-dim">
            {{ store.plan.sample_count }} slots · {{ store.plan.pitches.length }} keys × {{ store.plan.velocities.length }} velocity layers
            · {{ formatDuration(store.plan.total_secs) }}
            <div class="tabular-nums break-all" v-if="store.planPath">{{ store.planPath }}</div>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5">
          <h3>Rendered WAV</h3>
          <DropZone label="Ableton render (48 kHz)" :extensions="['wav']" hint="The track exported from the start to the end of the MIDI clip" @file="store.loadWav" />
          <div v-if="store.wav" class="text-fg-dim">
            {{ store.wav.sample_rate }} Hz · {{ store.wav.channels }} ch · {{ store.wav.bits_per_sample }}-bit · {{ formatDuration(store.wav.duration_secs) }}
            <div class="tabular-nums break-all">{{ store.wav.path }}</div>
            <div class="msg mt-1.5" :class="`msg-${store.renderCheck.level}`" v-if="store.renderCheck">{{ store.renderCheck.text }}</div>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5">
          <h3>Multi-sample</h3>
          <input type="text" v-model="store.name" placeholder="Keys IntGrand Close" />
          <div class="text-fg-dim">
            Output: <span class="tabular-nums">{{ store.safeName }}/</span> with
            <span class="tabular-nums">{{ store.safeName }}_C4_v087.wav</span>… and
            <span class="tabular-nums">{{ store.safeName }}.elmulti</span>
          </div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.ready" @click="pickDirAndSlice">
              <Scissors class="icon" />
              {{ store.running ? `Slicing ${store.done} / ${store.total}` : "Slice…" }}
            </button>
          </div>
          <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
          <div class="msg msg-ok" v-if="store.summary">
            {{ store.summary.ok }} OK · {{ store.summary.silence }} silent · {{ store.summary.clipped }} clipped · {{ store.summary.errors }} errors
            <div class="tabular-nums break-all">{{ store.summary.elmulti_path }}</div>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="panel" v-if="store.plan">
          <h3>Sample Slots <span class="text-fg-dim normal-case tracking-normal" v-if="store.summary">· click to audition</span></h3>
          <SlotGrid :plan="store.plan" :results="store.results" @pick="store.play" />
        </div>
        <div class="panel text-fg-dim" v-else>Load a plan.json to show the grid.</div>
      </div>
    </div>
  </div>
</template>
