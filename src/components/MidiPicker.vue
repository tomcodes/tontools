<script setup lang="ts">
import { ChevronDown, Piano, RefreshCw, X } from "lucide-vue-next";
import { computed, onMounted, ref, watch } from "vue";
import { shortName, useMidiStore } from "../stores/midi";
import type { VelocityCurve } from "../types";
import InfoHint from "./InfoHint.vue";

/** The choices of the Tonverk's VELOCITY TO VOL, with what each does. */
const CURVES: { value: VelocityCurve; label: string; hint: string }[] = [
  { value: "off", label: "Off", hint: "Every note at full volume, however hard it is played." },
  { value: "log", label: "Log", hint: "Bigger volume steps between soft notes than between hard ones." },
  { value: "lin", label: "Lin", hint: "Volume in proportion to how hard the note is played." },
  { value: "exp", label: "Exp", hint: "Bigger volume steps between hard notes than between soft ones." },
];

const midi = useMidiStore();
const menu = ref(false);
onMounted(midi.init);

async function toggle() {
  menu.value = !menu.value;
  if (menu.value) await midi.refresh();
}

async function choose(name: string | null) {
  await midi.open(name);
  if (!midi.error) menu.value = false;
}

/** Lights up for a moment on every note received. */
const lit = ref(false);
let timer: ReturnType<typeof setTimeout> | null = null;
watch(
  () => midi.activity,
  () => {
    lit.value = true;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => (lit.value = false), 120);
  },
);

/** The chosen device is not plugged in (it opens by itself when it comes back). */
const missing = computed(() => !!midi.wanted && !midi.current);
const label = computed(() => (midi.current ? shortName(midi.current) : midi.wanted ? shortName(midi.wanted) : "No MIDI input"));
</script>

<template>
  <div class="relative">
    <button
      class="bg-transparent border-none px-2 py-1 hover:bg-transparent hover:text-fg"
      :class="midi.current ? 'text-fg' : 'text-fg-dim'"
      :title="midi.current ? `MIDI input: ${midi.current}` : missing ? `${midi.wanted}: not connected, it is opened as soon as it is plugged in` : 'No MIDI input'"
      @click="toggle"
    >
      <Piano class="icon" />
      <span class="max-w-40 truncate" :class="{ 'line-through': missing }">{{ label }}</span>
      <span v-if="midi.current" class="w-1.5 h-1.5 rounded-full" :class="lit ? 'bg-accent' : 'bg-line'" aria-hidden="true"></span>
      <ChevronDown class="icon text-fg-dim" />
    </button>
    <template v-if="menu">
      <div class="fixed inset-0 z-40" @click="menu = false"></div>
      <div class="absolute right-0 top-full mt-1 z-50 w-96 max-w-[calc(100vw-24px)] panel flex flex-col gap-2 shadow-lg">
        <h3>MIDI input</h3>
        <div class="text-fg-dim">
          A MIDI keyboard plays the multi-sample open in Edit, the preset highlighted in Samples and the kit of the Kit Generator, on any channel, with the velocity of each note and the sustain pedal.
        </div>
        <div v-if="midi.inputs.length" class="flex flex-col gap-1.5">
          <button
            v-for="n in midi.inputs"
            :key="n"
            class="justify-start text-left"
            :class="{ primary: midi.current === n }"
            :title="n"
            @click="choose(n)"
          >
            <Piano class="icon" />{{ shortName(n) }}
          </button>
        </div>
        <div v-else class="text-fg-dim">No MIDI device found. Plug one in, then Refresh.</div>
        <div v-if="missing" class="text-warn">{{ shortName(midi.wanted!) }} is not connected: it is opened as soon as it is plugged in.</div>
        <div class="flex gap-2.5 items-center flex-wrap">
          <button @click="midi.refresh()"><RefreshCw class="icon" />Refresh</button>
          <button v-if="midi.current || midi.wanted" @click="choose(null)"><X class="icon" />None</button>
        </div>
        <div class="flex items-center gap-2 flex-wrap">
          <span>Velocity to volume</span>
          <InfoHint
            align="end"
            text="As the Tonverk's VELOCITY TO VOL: how hard a note is played sets its volume, even with a single velocity layer. The velocity still picks the velocity layer. The device's exact curves are not documented: these are close. The computer keyboard is not affected."
          />
          <div class="flex gap-1 ml-auto">
            <button
              v-for="c in CURVES"
              :key="c.value"
              :class="{ primary: midi.velocityCurve === c.value }"
              @click="midi.setVelocityCurve(c.value)"
            >
              {{ c.label }}
            </button>
          </div>
        </div>
        <div class="text-fg-dim">{{ CURVES.find((c) => c.value === midi.velocityCurve)?.hint }}</div>
        <div class="msg msg-err" v-if="midi.error">{{ midi.error }}</div>
      </div>
    </template>
  </div>
</template>
