<script setup lang="ts">
import { Search, X } from "lucide-vue-next";
import { ref } from "vue";

/** A search input with a magnifier and a clear button (shown once something is typed). Other
 * attributes (placeholder…) go to the input. `clearOnEsc`: Esc empties it, for screens where Esc
 * means nothing else (Samples and the Kit Generator keep Esc for the sound). */
defineOptions({ inheritAttrs: false });
const query = defineModel<string>({ required: true });
defineProps<{ clearOnEsc?: boolean }>();
const input = ref<HTMLInputElement | null>(null);

function clear() {
  query.value = "";
  input.value?.focus();
}
</script>

<template>
  <div class="relative">
    <Search class="icon absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-dim pointer-events-none" />
    <input ref="input" v-model="query" class="w-full pl-8 pr-8" v-bind="$attrs" @keydown.esc="clearOnEsc && query && (clear(), $event.stopPropagation())" />
    <button
      v-if="query"
      type="button"
      class="absolute right-1 top-1/2 -translate-y-1/2 p-1 border-0 bg-transparent hover:bg-transparent text-fg-dim hover:text-fg"
      aria-label="Clear the search"
      @click="clear"
    >
      <X class="icon" />
    </button>
  </div>
</template>
