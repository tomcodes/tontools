<script setup lang="ts">
// Squarified treemap (Bruls, Huizing, van Wijk) of one StorageNode: files are filled rectangles
// coloured by category, folders are nested boxes laid out recursively while there is room.
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { StorageNode } from "../types";
import { CATEGORY_COLOR } from "../stores/storage";
import { formatBytes } from "../format";

/** `highlight` = the node hovered elsewhere (the Contents listing): its cell, or the nearest drawn
 *  ancestor when it is too small or too deep to be drawn, gets an accent outline. */
const props = defineProps<{ node: StorageNode; highlight?: StorageNode | null }>();
const emit = defineEmits<{ open: [node: StorageNode]; hover: [node: StorageNode | null] }>();

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
interface Cell {
  node: StorageNode;
  rect: Rect;
  depth: number;
}

const PAD = 2;
const LABEL_H = 16;
/** Folders smaller than this are drawn flat, without laying out their children. */
const MIN_NEST = 28;
const MAX_DEPTH = 4;

const el = ref<HTMLElement | null>(null);
const size = ref({ w: 0, h: 0 });
let observer: ResizeObserver | null = null;

onMounted(() => {
  observer = new ResizeObserver(([e]) => {
    size.value = { w: e.contentRect.width, h: e.contentRect.height };
  });
  if (el.value) observer.observe(el.value);
});
onUnmounted(() => observer?.disconnect());

/** Lays `items` (descending sizes) into `rect`, strip by strip along the shorter side. */
function squarify(items: StorageNode[], rect: Rect): { node: StorageNode; rect: Rect }[] {
  const out: { node: StorageNode; rect: Rect }[] = [];
  const total = items.reduce((s, n) => s + n.size, 0);
  if (total <= 0 || rect.w <= 0 || rect.h <= 0) return out;
  const scale = (rect.w * rect.h) / total;
  let { x, y, w, h } = rect;
  let row: StorageNode[] = [];
  let rowArea = 0;

  const worst = (areas: number[], side: number): number => {
    const sum = areas.reduce((a, b) => a + b, 0);
    const max = Math.max(...areas);
    const min = Math.min(...areas);
    const s2 = side * side;
    return Math.max((s2 * max) / (sum * sum), (sum * sum) / (s2 * min));
  };

  const flush = () => {
    if (!row.length) return;
    const horizontal = w >= h; // strip along the shorter side: a column when wide, a row when tall
    const side = horizontal ? h : w;
    const thickness = rowArea / side;
    let off = 0;
    for (const n of row) {
      const len = (n.size * scale) / thickness;
      out.push({
        node: n,
        rect: horizontal ? { x, y: y + off, w: thickness, h: len } : { x: x + off, y, w: len, h: thickness },
      });
      off += len;
    }
    if (horizontal) {
      x += thickness;
      w -= thickness;
    } else {
      y += thickness;
      h -= thickness;
    }
    row = [];
    rowArea = 0;
  };

  for (const n of items) {
    if (n.size <= 0) continue;
    const area = n.size * scale;
    const side = Math.min(w, h);
    if (row.length) {
      const before = worst(row.map((r) => r.size * scale), side);
      const after = worst([...row.map((r) => r.size * scale), area], side);
      if (after > before) flush();
    }
    row.push(n);
    rowArea += area;
  }
  flush();
  return out;
}

function layout(node: StorageNode, rect: Rect, depth: number, out: Cell[]) {
  for (const { node: child, rect: r } of squarify(node.children, rect)) {
    if (r.w < 1 || r.h < 1) continue;
    out.push({ node: child, rect: r, depth });
    if (child.is_dir && depth < MAX_DEPTH && r.w > MIN_NEST && r.h > MIN_NEST + LABEL_H) {
      layout(child, { x: r.x + PAD, y: r.y + LABEL_H, w: r.w - 2 * PAD, h: r.h - LABEL_H - PAD }, depth + 1, out);
    }
  }
}

const cells = computed<Cell[]>(() => {
  const out: Cell[] = [];
  if (size.value.w > 0 && size.value.h > 0) layout(props.node, { x: 0, y: 0, w: size.value.w, h: size.value.h }, 0, out);
  return out;
});

const isAncestorOrSelf = (rel: string, of: string) =>
  rel === of || (of.startsWith(rel) && (of[rel.length] === "/" || of[rel.length] === "\\"));

/** `rel` of the cell to outline: the highlighted node itself, else its deepest drawn ancestor. */
const highlightRel = computed<string | null>(() => {
  const target = props.highlight?.rel;
  if (!target) return null;
  let best: string | null = null;
  for (const c of cells.value) {
    if (isAncestorOrSelf(c.node.rel, target) && (best === null || c.node.rel.length > best.length)) best = c.node.rel;
  }
  return best;
});

function style(c: Cell) {
  return { left: `${c.rect.x}px`, top: `${c.rect.y}px`, width: `${c.rect.w}px`, height: `${c.rect.h}px` };
}
function fill(c: Cell) {
  return c.node.is_dir ? "transparent" : CATEGORY_COLOR[c.node.category ?? "other"];
}
function showLabel(c: Cell) {
  return c.rect.w > 48 && c.rect.h > LABEL_H;
}
</script>

<template>
  <div ref="el" class="relative w-full h-full overflow-hidden bg-bg-3 rounded-md" @mouseleave="emit('hover', null)">
    <div
      v-for="c in cells"
      :key="c.node.rel || '/'"
      class="absolute overflow-hidden border"
      :class="[
        c.node.is_dir ? 'border-line cursor-zoom-in hover:border-fg-dim' : 'border-bg hover:brightness-125',
        c.node.rel === highlightRel && 'outline-2 -outline-offset-2 outline-accent brightness-125',
      ]"
      :style="{ ...style(c), background: fill(c), zIndex: c.depth }"
      :title="`${c.node.rel}\n${formatBytes(c.node.size)}`"
      @mouseover.stop="emit('hover', c.node)"
      @click.stop="c.node.is_dir && emit('open', c.node)"
    >
      <span
        v-if="showLabel(c)"
        class="block px-1 text-[11px] leading-4 whitespace-nowrap overflow-hidden text-ellipsis pointer-events-none"
        :class="c.node.is_dir ? 'text-fg' : 'text-on-swatch'"
      >{{ c.node.name }}</span>
    </div>
  </div>
</template>
