<script setup lang="ts">
import { FileMusic, GripVertical } from "lucide-vue-next";
import { ref } from "vue";
import { startDrag } from "@crabnebula/tauri-plugin-drag";

/** A file on disk that can be dragged out of Tontools into another app (the MIDI file into Ableton
 * Live), as if it came from the file manager. The drag image is drawn here from the theme tokens. */
const props = defineProps<{ path: string; label: string }>();
const status = ref<string | null>(null);

function dragImage(): string {
  const css = getComputedStyle(document.documentElement);
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d")!;
  g.fillStyle = css.getPropertyValue("--accent").trim();
  g.beginPath();
  g.roundRect(4, 4, 56, 56, 10);
  g.fill();
  g.fillStyle = css.getPropertyValue("--on-accent").trim();
  g.font = "bold 15px system-ui, sans-serif";
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText("MIDI", 32, 33);
  return c.toDataURL("image/png");
}

async function drag() {
  status.value = null;
  try {
    await startDrag({ item: [props.path], icon: dragImage() }, (r) => {
      status.value = r.result === "Dropped" ? "Dropped." : "Cancelled.";
    });
  } catch (e) {
    status.value = `Dragging failed: ${e}`;
  }
}
</script>

<template>
  <div class="flex flex-col gap-1">
    <div
      class="flex items-center gap-2.5 px-3 py-2.5 rounded-lg bg-bg-3 border border-line hover:border-accent cursor-grab active:cursor-grabbing select-none"
      :title="path"
      @mousedown.left.prevent="drag"
    >
      <GripVertical class="icon text-fg-dim shrink-0" />
      <FileMusic class="w-5 h-5 text-accent shrink-0" />
      <span class="flex flex-col min-w-0">
        <span class="font-semibold truncate">{{ label }}</span>
        <span class="text-fg-dim text-[12px]">Drag it onto a MIDI track in Live</span>
      </span>
    </div>
    <div class="text-fg-dim text-[12px]" v-if="status">{{ status }}</div>
  </div>
</template>
