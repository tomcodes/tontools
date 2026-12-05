<script setup lang="ts">
/** A piano played from the computer keyboard (as in Ableton Live: the middle letter row = white keys, the
 *  row above = black keys, octave down / up keys), by clicking its keys, or from the MIDI keyboard (lit
 *  only: the MIDI notes go to the armed instrument by themselves). Sends `live_note` to the instrument
 *  armed on the live output. Keys typed into a field are left alone. */
import { Minus, Plus } from "lucide-vue-next";
import { computed, onMounted, onUnmounted, reactive, ref } from "vue";
import { api } from "../api";
import { KEY_NOTES, OCTAVE_DOWN, OCTAVE_UP } from "../stores/samples";
import { useMidiStore } from "../stores/midi";
import { keyLabel } from "../keyboardLayout";
import { noteName } from "../format";

const props = defineProps<{
  /** False while the instrument is loading: the keys are greyed out. */
  enabled: boolean;
  velocity: number;
  /** Pitches of the key zones (a dot on their keys). */
  pitches: number[];
  /** The key zone shown: its key is outlined when it is in reach (the octave stays where the user put it, from C3). */
  focus?: number | null;
}>();

/** First key at octave shift 0: C3. */
const BASE_NOTE = 48;
const octave = ref(0);
/** Keys held down → the note each one started, so an octave change mid-chord still releases them. */
const held = reactive(new Map<string, number>());
const midi = useMidiStore();

const noteOf = (code: string) => (KEY_NOTES[code] === undefined ? null : BASE_NOTE + octave.value * 12 + KEY_NOTES[code]);
const inRange = (o: number) => BASE_NOTE + o * 12 >= 0 && BASE_NOTE + o * 12 + 16 <= 127;


function down(code: string): boolean {
  if (code === OCTAVE_DOWN || code === OCTAVE_UP) {
    const next = octave.value + (code === OCTAVE_UP ? 1 : -1);
    if (inRange(next)) octave.value = next;
    return true;
  }
  const note = noteOf(code);
  if (note === null) return false;
  if (held.has(code) || !props.enabled) return true;
  held.set(code, note);
  api.liveNote(note, props.velocity).catch(() => {});
  return true;
}
function up(code: string) {
  const note = held.get(code);
  if (note === undefined) return;
  held.delete(code);
  if (![...held.values()].includes(note)) api.liveNote(note, 0).catch(() => {});
}
function allOff() {
  held.clear();
  api.liveAllOff().catch(() => {});
}

function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null;
  if (t && ["INPUT", "SELECT", "TEXTAREA"].includes(t.tagName)) return;
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.repeat && (e.code === OCTAVE_DOWN || e.code === OCTAVE_UP)) return e.preventDefault();
  if (down(e.code)) e.preventDefault();
}
const onKeyUp = (e: KeyboardEvent) => up(e.code);
onMounted(() => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("keyup", onKeyUp);
  window.addEventListener("blur", allOff);
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("keyup", onKeyUp);
  window.removeEventListener("blur", allOff);
  allOff();
});

/** One key per computer key, C to E (17 keys), black keys over the white ones; positions in percent. */
const WHITE = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16];
const keys = computed(() => {
  const w = 100 / WHITE.length;
  return Object.entries(KEY_NOTES).map(([code, offset]) => {
    const white = WHITE.indexOf(offset);
    const note = BASE_NOTE + octave.value * 12 + offset;
    const base = { code, note, zone: props.pitches.includes(note), focus: props.focus === note };
    if (white >= 0) return { ...base, black: false, left: white * w, width: w };
    const before = WHITE.filter((o) => o < offset).length;
    return { ...base, black: true, left: before * w - w * 0.3, width: w * 0.6 };
  });
});
const lit = (note: number) => [...held.values()].includes(note) || midi.notes.has(note);
</script>

<template>
  <div class="flex flex-col gap-2">
    <div class="relative h-24 select-none touch-none" aria-label="Keyboard">
      <div
        v-for="k in keys"
        :key="k.code"
        class="absolute rounded-b flex flex-col justify-end items-center pb-1 text-[11px] border"
        :class="[
          enabled ? 'cursor-pointer' : 'opacity-40 pointer-events-none',
          k.black ? 'h-[62%] z-10 border-bg' : 'h-full border-line',
          lit(k.note) ? 'bg-accent text-on-accent' : k.black ? 'bg-fg text-bg' : 'bg-bg-3 text-fg',
          k.focus ? 'outline-2 outline-accent -outline-offset-2' : '',
        ]"
        :style="{ left: k.left + '%', width: k.width + '%' }"
        :title="`${noteName(k.note)} · key ${keyLabel(k.code)}${k.zone ? ' · key zone' : ''}`"
        @pointerdown.prevent="down(k.code)"
        @pointerup="up(k.code)"
        @pointerleave="up(k.code)"
      >
        <span v-if="k.zone" class="w-1.5 h-1.5 rounded-full mb-0.5" :class="lit(k.note) ? 'bg-on-accent' : 'bg-accent'"></span>
        <span class="font-semibold">{{ keyLabel(k.code) }}</span>
        <span v-if="!k.black" class="opacity-70">{{ noteName(k.note) }}</span>
      </div>
    </div>
    <div class="flex items-center gap-2 flex-wrap">
      <button class="px-2" @click="down(OCTAVE_DOWN)" :title="`Octave down (${keyLabel(OCTAVE_DOWN)})`"><Minus class="icon" /></button>
      <span class="tabular-nums">{{ keyLabel("KeyA") }} = {{ noteName(BASE_NOTE + octave * 12) }}</span>
      <button class="px-2" @click="down(OCTAVE_UP)" :title="`Octave up (${keyLabel(OCTAVE_UP)})`"><Plus class="icon" /></button>
      <span class="text-fg-dim text-[12px]">velocity {{ velocity }}</span>
    </div>
  </div>
</template>
