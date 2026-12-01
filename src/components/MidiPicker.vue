<script setup lang="ts">
import { ChevronDown, Piano, RefreshCw, X } from "lucide-vue-next";
import { computed, onMounted, ref, watch } from "vue";
import { shortName, useMidiStore } from "../stores/midi";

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
          A MIDI keyboard plays the preset highlighted in the Samples tool, on any channel, with the velocity of each note.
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
        <div class="msg msg-err" v-if="midi.error">{{ midi.error }}</div>
      </div>
    </template>
  </div>
</template>
