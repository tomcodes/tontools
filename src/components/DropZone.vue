<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { Upload } from "lucide-vue-next";

const props = defineProps<{
  label: string;
  extensions: string[];
  hint?: string;
  /** A button instead of the big zone (a file already open): a file dropped anywhere on the window still opens. */
  compact?: string;
}>();
const emit = defineEmits<{ (e: "file", path: string): void }>();

const hover = ref(false);
let unlisten: UnlistenFn | null = null;

function matches(path: string) {
  const lower = path.toLowerCase();
  return props.extensions.some((x) => lower.endsWith(`.${x}`));
}

onMounted(async () => {
  unlisten = await getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type === "over" || event.payload.type === "enter") hover.value = true;
    else if (event.payload.type === "leave") hover.value = false;
    else if (event.payload.type === "drop") {
      hover.value = false;
      const path = event.payload.paths.find(matches);
      if (path) emit("file", path);
    }
  });
});
onUnmounted(() => unlisten?.());

async function browse() {
  const path = await open({ multiple: false, filters: [{ name: props.label, extensions: props.extensions }] });
  if (typeof path === "string") emit("file", path);
}
</script>

<template>
  <button v-if="compact" class="justify-start" :class="{ 'border-accent': hover }" @click="browse"><Upload class="icon" />{{ compact }}</button>
  <div
    v-else
    class="group border border-dashed rounded-md p-[18px] text-center cursor-pointer hover:border-accent hover:bg-bg-3"
    :class="hover ? 'border-accent bg-bg-3' : 'border-line bg-bg-2'"
    @click="browse"
  >
    <Upload class="w-[22px] h-[22px] mx-auto mb-1.5 group-hover:text-accent" :class="hover ? 'text-accent' : 'text-fg-dim'" />
    <div class="font-semibold mb-1">{{ label }}</div>
    <div class="text-fg-dim" v-if="hint">{{ hint }}</div>
    <div class="text-fg-dim">Drop a file here or click to browse</div>
  </div>
</template>
