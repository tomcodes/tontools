<script setup lang="ts">
/** Edit's "Find loops…": Find Loop on every sample slot, with its settings and what to do with the loops already set. */
import { Repeat, X } from "lucide-vue-next";
import { onMounted, onUnmounted, ref } from "vue";
import { useEditStore } from "../stores/edit";
import LoopSearchOptions from "./LoopSearchOptions.vue";

const emit = defineEmits<{ (e: "close"): void; (e: "start", replace: boolean): void }>();
const store = useEditStore();
/** Slots that already loop: looked at again only when the user says so. */
const replace = ref(false);

const onKey = (e: KeyboardEvent) => {
  if (e.key === "Escape") emit("close");
};
onMounted(() => window.addEventListener("keydown", onKey));
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div class="fixed inset-0 bg-[rgb(0_0_0/.55)] flex items-center justify-center z-50" @click.self="emit('close')">
    <div class="w-[520px] max-w-[calc(100vw-40px)] bg-bg-2 border border-line rounded-[10px] px-[22px] py-5 flex flex-col gap-4" role="dialog" aria-label="Find loops">
      <div class="flex items-center justify-between">
        <h2 class="m-0 text-xl tracking-[.04em]">Find loops</h2>
        <button class="bg-transparent border-none text-fg-dim hover:bg-transparent hover:text-fg" @click="emit('close')" aria-label="Close"><X class="icon" /></button>
      </div>
      <div class="text-fg-dim text-[12px]">
        Looks for a loop in the held part of every sample slot. A slot without one (a one-shot, a drum, a piano note that
        fades) is left as it is. The loops found are written into the slots; nothing is saved until you Save.
      </div>
      <LoopSearchOptions />
      <div class="flex flex-col gap-1.5" v-if="store.loopedCount">
        <div>{{ store.loopedCount }} sample slot(s) already have a loop:</div>
        <label class="flex items-center gap-2 cursor-pointer"><input type="radio" :value="false" v-model="replace" />Keep their loops</label>
        <label class="flex items-center gap-2 cursor-pointer"><input type="radio" :value="true" v-model="replace" />Look for a new loop in those too</label>
      </div>
      <div class="flex gap-2.5 justify-end">
        <button @click="emit('close')">Cancel</button>
        <button class="primary" @click="emit('start', replace)"><Repeat class="icon" />Find loops</button>
      </div>
    </div>
  </div>
</template>
