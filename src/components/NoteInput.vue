<script setup lang="ts">
import { ref, watch } from "vue";
import { noteName, parseNote } from "../format";

/** A note typed by name ("A0", "C#4", "Db4") or MIDI number, always shown by name; ↑ / ↓ move it a semitone. */
const props = withDefaults(defineProps<{ modelValue: number; min?: number; max?: number }>(), { min: 0, max: 127 });
const emit = defineEmits<{ "update:modelValue": [value: number] }>();

const text = ref(noteName(props.modelValue));
const bad = ref(false);
watch(
  () => props.modelValue,
  (v) => {
    text.value = noteName(v);
    bad.value = false;
  },
);

const clamp = (n: number) => Math.min(props.max, Math.max(props.min, n));

function commit() {
  const n = parseNote(text.value);
  if (n === null) {
    bad.value = true;
    return;
  }
  bad.value = false;
  const v = clamp(n);
  text.value = noteName(v);
  if (v !== props.modelValue) emit("update:modelValue", v);
}

function step(e: KeyboardEvent, by: number) {
  e.preventDefault();
  const v = clamp(props.modelValue + by);
  text.value = noteName(v);
  bad.value = false;
  if (v !== props.modelValue) emit("update:modelValue", v);
}
</script>

<template>
  <input
    type="text"
    class="w-[90px] text-right tabular-nums"
    :class="{ 'border-bad! text-bad': bad }"
    v-model="text"
    spellcheck="false"
    :title="`MIDI note ${modelValue}. Type a note name such as A0 or C#4; ↑ / ↓ move it a semitone`"
    @blur="commit"
    @keydown.enter="commit"
    @keydown.up="step($event, 1)"
    @keydown.down="step($event, -1)"
    @keydown.esc="text = noteName(modelValue); bad = false"
  />
</template>
