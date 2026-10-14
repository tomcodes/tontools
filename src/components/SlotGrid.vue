<script setup lang="ts">
import { computed } from "vue";
import type { Plan, SlotResult, SlotStatus } from "../types";
import { noteName } from "../format";

const props = defineProps<{
  plan: Plan;
  results: Map<number, SlotResult>;
}>();
const emit = defineEmits<{ (e: "pick", index: number): void }>();

// Rows: velocities descending; columns: pitches ascending.
const rows = computed(() => [...props.plan.velocities].reverse());
const layerCount = computed(() => props.plan.velocities.length);

function slotIndex(pitchIdx: number, velocity: number) {
  const vi = props.plan.velocities.indexOf(velocity);
  return pitchIdx * layerCount.value + vi;
}
function statusOf(index: number): SlotStatus {
  return props.results.get(index)?.status ?? "pending";
}
function title(index: number) {
  const r = props.results.get(index);
  const s = props.plan.slots[index];
  const base = `${s.note_name} v${s.velocity} · ${s.start.toFixed(2)} s`;
  if (!r) return base;
  const peak = r.peak_db > -199 ? ` · peak ${r.peak_db.toFixed(1)} dBFS` : "";
  return `${base}${peak}${r.message ? ` · ${r.message}` : ""}${r.file ? `\n${r.file}` : ""}`;
}

/** Cell and legend swatch colour per status. */
const STATUS_CLASS: Record<SlotStatus, string> = {
  ok: "bg-accent",
  silence: "bg-line",
  clipped: "bg-warn",
  error: "bg-bad",
  pending: "bg-bg-3",
};
const LEGEND: SlotStatus[] = ["ok", "silence", "clipped", "error", "pending"];
</script>

<template>
  <div class="overflow-auto">
    <table class="border-separate border-spacing-0.5">
      <thead>
        <tr>
          <th></th>
          <th v-for="p in plan.pitches" :key="p" class="font-medium text-fg-dim text-[11px] px-0.5 text-center">{{ noteName(p) }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="v in rows" :key="v">
          <th class="font-medium text-fg-dim text-[11px] px-0.5 text-center tabular-nums">{{ v }}</th>
          <td
            v-for="(p, pi) in plan.pitches"
            :key="p"
            class="w-[22px] h-[18px] rounded-[3px] cursor-pointer hover:outline hover:outline-1 hover:outline-fg"
            :class="STATUS_CLASS[statusOf(slotIndex(pi, v))]"
            :title="title(slotIndex(pi, v))"
            @click="emit('pick', slotIndex(pi, v))"
          ></td>
        </tr>
      </tbody>
    </table>
    <div class="flex gap-4 mt-2.5 text-fg-dim">
      <span v-for="s in LEGEND" :key="s"><i class="inline-block w-2.5 h-2.5 rounded-sm mr-1 align-middle" :class="STATUS_CLASS[s]"></i>{{ s === "ok" ? "OK" : s }}</span>
    </div>
  </div>
</template>
