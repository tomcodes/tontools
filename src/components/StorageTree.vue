<script setup lang="ts">
// ncdu-style listing of one StorageNode: children by descending size, folders unfold in place.
// `total` scales the bars (the size of the folder shown in the treemap); `expanded` holds the
// `rel` of every unfolded folder and is shared by the whole tree.
import { ChevronDown, ChevronRight } from "lucide-vue-next";
import type { StorageNode } from "../types";
import { CATEGORY_COLOR } from "../stores/storage";
import { formatBytes } from "../format";

const props = defineProps<{ node: StorageNode; total: number; expanded: Set<string>; depth?: number }>();
const emit = defineEmits<{ hover: [node: StorageNode | null] }>();

const depth = props.depth ?? 0;
const percent = (size: number) => (props.total ? (size / props.total) * 100 : 0);

function toggle(n: StorageNode) {
  if (!n.is_dir) return;
  if (props.expanded.has(n.rel)) props.expanded.delete(n.rel);
  else props.expanded.add(n.rel);
}
</script>

<template>
  <template v-for="c in node.children" :key="c.rel">
    <div
      class="flex items-center gap-1.5 py-px rounded hover:bg-bg-3"
      :class="c.is_dir ? 'cursor-pointer' : 'cursor-default'"
      :style="{ paddingLeft: `${depth * 14}px` }"
      :title="c.rel"
      @click="toggle(c)"
      @mouseenter="emit('hover', c)"
      @mouseleave="emit('hover', null)"
    >
      <span class="w-3.5 h-3.5 shrink-0 inline-flex items-center justify-center text-fg-dim">
        <template v-if="c.is_dir">
          <ChevronDown v-if="expanded.has(c.rel)" class="icon" />
          <ChevronRight v-else class="icon" />
        </template>
        <span v-else class="inline-block w-2.5 h-2.5 rounded-sm" :style="{ background: CATEGORY_COLOR[c.category!] }"></span>
      </span>
      <span class="w-14 shrink-0 text-right text-fg-dim">{{ formatBytes(c.size) }}</span>
      <span class="w-14 shrink-0 h-2 rounded bg-bg-3 overflow-hidden">
        <span class="block h-full bg-fg-dim/60" :style="{ width: `${percent(c.size)}%` }"></span>
      </span>
      <span class="truncate flex-1 min-w-0" :class="{ 'font-medium': c.is_dir }">{{ c.name }}<span v-if="c.is_dir" class="text-fg-dim">/</span></span>
    </div>
    <StorageTree
      v-if="c.is_dir && expanded.has(c.rel)"
      :node="c"
      :total="total"
      :expanded="expanded"
      :depth="depth + 1"
      @hover="emit('hover', $event)"
    />
  </template>
</template>
