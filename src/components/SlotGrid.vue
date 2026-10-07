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
</script>

<template>
  <div class="grid-wrap">
    <table class="grid">
      <thead>
        <tr>
          <th></th>
          <th v-for="p in plan.pitches" :key="p">{{ noteName(p) }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="v in rows" :key="v">
          <th class="mono">{{ v }}</th>
          <td
            v-for="(p, pi) in plan.pitches"
            :key="p"
            :class="statusOf(slotIndex(pi, v))"
            :title="title(slotIndex(pi, v))"
            @click="emit('pick', slotIndex(pi, v))"
          ></td>
        </tr>
      </tbody>
    </table>
    <div class="legend dim">
      <span><i class="ok"></i> OK</span>
      <span><i class="silence"></i> silence</span>
      <span><i class="clipped"></i> clipped</span>
      <span><i class="error"></i> error</span>
      <span><i class="pending"></i> pending</span>
    </div>
  </div>
</template>

<style scoped>
.grid-wrap { overflow: auto; }
.grid { border-collapse: separate; border-spacing: 2px; }
.grid th { font-weight: 500; color: var(--fg-dim); font-size: 11px; padding: 0 2px; text-align: center; }
.grid td {
  width: 22px;
  height: 18px;
  border-radius: 3px;
  background: var(--bg-3);
  cursor: pointer;
}
.grid td:hover { outline: 1px solid var(--fg); }
td.ok, i.ok { background: var(--accent); }
td.silence, i.silence { background: var(--line); }
td.clipped, i.clipped { background: var(--warn); }
td.error, i.error { background: var(--bad); }
td.pending, i.pending { background: var(--bg-3); }
.legend { display: flex; gap: 16px; margin-top: 10px; }
.legend i { display: inline-block; width: 10px; height: 10px; border-radius: 2px; margin-right: 4px; vertical-align: middle; }
</style>
