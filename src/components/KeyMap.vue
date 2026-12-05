<script setup lang="ts">
import { computed, ref } from "vue";
import { noteName } from "../format";
import type { KeyZone } from "../types";

/** Which key zone each key plays and how far its sample is transposed there, as the sampler maps it
 *  (nearest key zone by pitch, a tie to the lower one; transposed by note − key center). The Tonverk's own
 *  rule is not documented: this is the assumption Preview and the keyboard use too. */
const props = defineProps<{ zones: KeyZone[]; selected: number }>();
const emit = defineEmits<{ select: [zoneIndex: number] }>();

/** Transposition from this many semitones on is drawn as a warning (beyond a fifth, the sound changes). */
const FAR = 7;
/** Half the chart's height = this many semitones. */
const SCALE = 12;
const H = 64;

const keys = computed(() => {
  const zs = props.zones;
  if (!zs.length) return [];
  const lo = Math.max(0, zs[0].pitch - 12);
  const hi = Math.min(127, zs[zs.length - 1].pitch + 12);
  const out: { note: number; zone: number; shift: number; outside: boolean }[] = [];
  for (let note = lo; note <= hi; note++) {
    let best = 0;
    zs.forEach((z, i) => {
      const d = Math.abs(z.pitch - note);
      const b = Math.abs(zs[best].pitch - note);
      if (d < b || (d === b && z.pitch < zs[best].pitch)) best = i;
    });
    out.push({ note, zone: best, shift: note - zs[best]["key-center"], outside: note < zs[0].pitch || note > zs[zs.length - 1].pitch });
  }
  return out;
});

/** The farthest transposition between the lowest and the highest key zone. */
const farthest = computed(() => keys.value.filter((k) => !k.outside).reduce((m, k) => Math.max(m, Math.abs(k.shift)), 0));
const black = (n: number) => [1, 3, 6, 8, 10].includes(n % 12);
const hover = ref<number | null>(null);
const hovered = computed(() => keys.value.find((k) => k.note === hover.value) ?? null);
const fmt = (s: number) => {
  const r = Math.round(s * 10) / 10;
  return `${r > 0 ? "+" : ""}${r}`;
};
</script>

<template>
  <div class="flex flex-col gap-1.5">
    <svg
      v-if="keys.length"
      :viewBox="`0 0 ${keys.length} ${H}`"
      preserveAspectRatio="none"
      class="w-full h-16 block cursor-pointer"
      @mouseleave="hover = null"
    >
      <g v-for="(k, i) in keys" :key="k.note" @mouseenter="hover = k.note" @click="emit('select', k.zone)">
        <!-- The key zone the key belongs to: alternate shades, the shown one in accent. -->
        <rect
          :x="i"
          y="0"
          width="1"
          :height="H"
          :class="k.zone === selected ? 'fill-accent/25' : k.zone % 2 ? 'fill-bg-3' : 'fill-bg-2'"
        />
        <rect v-if="black(k.note)" :x="i" y="0" width="1" height="3" class="fill-fg-dim/40" />
        <!-- Transposition: up = played higher than recorded, down = lower. -->
        <rect
          :x="i + 0.15"
          :y="k.shift >= 0 ? H / 2 - (Math.min(SCALE, k.shift) / SCALE) * (H / 2 - 4) : H / 2"
          width="0.7"
          :height="Math.max(0.6, (Math.min(SCALE, Math.abs(k.shift)) / SCALE) * (H / 2 - 4))"
          :class="Math.abs(k.shift) >= FAR ? 'fill-warn' : k.outside ? 'fill-fg-dim' : 'fill-fg'"
          :opacity="hover === k.note ? 1 : 0.75"
        />
        <!-- The key zone's own key. -->
        <rect v-if="zones[k.zone].pitch === k.note" :x="i + 0.1" :y="H - 5" width="0.8" height="5" class="fill-accent" />
      </g>
      <line x1="0" :x2="keys.length" :y1="H / 2" :y2="H / 2" class="stroke-line" stroke-width="0.4" vector-effect="non-scaling-stroke" />
    </svg>
    <div class="relative h-3.5 text-[10px] text-fg-dim tabular-nums">
      <span
        v-for="(k, i) in keys.filter((k) => k.note % 12 === 0)"
        :key="i"
        class="absolute -translate-x-1/2"
        :style="{ left: ((keys.indexOf(k) + 0.5) / keys.length) * 100 + '%' }"
      >{{ noteName(k.note) }}</span>
    </div>
    <div class="text-[12px] min-h-4">
      <template v-if="hovered">
        {{ noteName(hovered.note) }} plays the key zone {{ noteName(zones[hovered.zone].pitch) }},
        <span :class="Math.abs(hovered.shift) >= FAR ? 'text-warn' : ''">{{ fmt(hovered.shift) }} semitone(s)</span> from its sample<template v-if="hovered.outside"> (outside the key zones)</template>.
      </template>
      <span v-else class="text-fg-dim">
        Between the lowest and the highest key zone, a sample is played at most {{ fmt(farthest).replace("+", "") }} semitone(s) from where it was
        recorded<template v-if="farthest >= FAR">: the keys in orange may sound unnatural, a key zone is missing there</template>.
      </span>
    </div>
  </div>
</template>
