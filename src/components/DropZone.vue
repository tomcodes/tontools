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
  <div class="drop" :class="{ hover }" @click="browse">
    <Upload class="drop-icon" />
    <div class="drop-label">{{ label }}</div>
    <div class="dim" v-if="hint">{{ hint }}</div>
    <div class="dim">Drop a file here or click to browse</div>
  </div>
</template>

<style scoped>
.drop {
  border: 1px dashed var(--line);
  border-radius: 6px;
  padding: 18px;
  text-align: center;
  cursor: pointer;
  background: var(--bg-2);
}
.drop:hover, .drop.hover { border-color: var(--accent); background: var(--bg-3); }
.drop-label { font-weight: 600; margin-bottom: 4px; }
.drop-icon { width: 22px; height: 22px; color: var(--fg-dim); margin-bottom: 6px; }
.drop:hover .drop-icon, .drop.hover .drop-icon { color: var(--accent); }
</style>
