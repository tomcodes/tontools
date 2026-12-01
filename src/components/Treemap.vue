<script setup lang="ts">
// Squarified treemap (Bruls, Huizing, van Wijk) of one StorageNode: files are filled rectangles
// coloured by category, folders are nested boxes laid out recursively while there is room.
// A folder of 200 000 files must stay light: at most about MAX_CELLS cells are drawn (the smallest
// children of a folder share one "N smaller items" cell) and hovering never re-renders the cells.
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { StorageNode } from "../types";
import { CATEGORY_COLOR } from "../stores/storage";
import { formatBytes } from "../format";

/** `highlight` = the hovered node: its cell, or the nearest drawn ancestor when it is too small or
 *  too deep to be drawn, gets an accent outline. */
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
  /** The folder this cell belongs to. */
  parent: StorageNode;
}

const PAD = 2;
const LABEL_H = 16;
/** Folders smaller than this are drawn flat, without laying out their children. */
const MIN_NEST = 28;
const MAX_DEPTH = 4;
/** Budget of the whole treemap: one DOM element per cell is what costs, not the layout. */
const MAX_CELLS = 3000;
/** Smallest area of a cell in px², on a small treemap where the budget alone would allow less. */
const MIN_AREA = 36;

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

/** The grouped cell has no category: real files always have one. */
const isGroup = (n: StorageNode) => !n.is_dir && !n.category;

/** `node`'s children to draw in `rect`: those smaller than `minArea` become one group (children come
 *  sorted by descending size, so they are the tail). */
function visibleChildren(node: StorageNode, rect: Rect, minArea: number): StorageNode[] {
  const total = node.children.reduce((s, n) => s + n.size, 0);
  if (total <= 0) return node.children;
  const minSize = (minArea * total) / (rect.w * rect.h);
  const cut = node.children.findIndex((n) => n.size < minSize);
  if (cut < 0) return node.children;
  const small = node.children.slice(cut).filter((n) => n.size > 0);
  if (small.length < 2) return node.children;
  const name = `${small.length} smaller items`;
  const group: StorageNode = {
    name,
    rel: node.rel ? `${node.rel}/${name}` : name,
    size: small.reduce((s, n) => s + n.size, 0),
    is_dir: false,
    category: null,
    children: [],
  };
  return [...node.children.slice(0, cut), group].sort((a, b) => b.size - a.size);
}

function layout(node: StorageNode, rect: Rect, depth: number, minArea: number, out: Cell[]) {
  for (const { node: child, rect: r } of squarify(visibleChildren(node, rect, minArea), rect)) {
    if (r.w < 1 || r.h < 1) continue;
    out.push({ node: child, rect: r, depth, parent: node });
    if (child.is_dir && depth < MAX_DEPTH && r.w > MIN_NEST && r.h > MIN_NEST + LABEL_H) {
      layout(child, { x: r.x + PAD, y: r.y + LABEL_H, w: r.w - 2 * PAD, h: r.h - LABEL_H - PAD }, depth + 1, minArea, out);
    }
  }
}

const cells = computed<Cell[]>(() => {
  const out: Cell[] = [];
  const { w, h } = size.value;
  if (w > 0 && h > 0) layout(props.node, { x: 0, y: 0, w, h }, 0, Math.max(MIN_AREA, (w * h) / MAX_CELLS), out);
  return out;
});

const isAncestorOrSelf = (rel: string, of: string) =>
  rel === of || (of.startsWith(rel) && (of[rel.length] === "/" || of[rel.length] === "\\"));

/** The cell to outline: the highlighted node itself, else its deepest drawn ancestor. */
const highlightCell = computed<Cell | null>(() => {
  const target = props.highlight?.rel;
  if (!target) return null;
  let best: Cell | null = null;
  for (const c of cells.value) {
    if (isAncestorOrSelf(c.node.rel, target) && (!best || c.node.rel.length > best.node.rel.length)) best = c;
  }
  return best;
});

function style(c: Cell) {
  return { left: `${c.rect.x}px`, top: `${c.rect.y}px`, width: `${c.rect.w}px`, height: `${c.rect.h}px` };
}
function fill(c: Cell) {
  if (c.node.is_dir) return "transparent";
  return c.node.category ? CATEGORY_COLOR[c.node.category] : "var(--line)";
}
/** What a click opens: a folder, or for a group the folder it belongs to unless already shown. */
function opens(c: Cell): StorageNode | null {
  if (c.node.is_dir) return c.node;
  return isGroup(c.node) && c.parent !== props.node ? c.parent : null;
}
function open(c: Cell) {
  const target = opens(c);
  if (target) emit("open", target);
}
function showLabel(c: Cell) {
  return c.rect.w > 48 && c.rect.h > LABEL_H;
}
</script>

<template>
  <div ref="el" class="relative w-full h-full overflow-hidden bg-bg-3 rounded-md" @mouseleave="emit('hover', null)">
    <!-- v-memo: `highlight` changes on every mouse move and must not walk the cells. -->
    <div v-memo="[cells]">
      <div
        v-for="c in cells"
        :key="c.node.rel || '/'"
        class="absolute overflow-hidden border"
        :class="[
          c.node.is_dir ? 'border-line hover:border-fg-dim' : 'border-bg hover:brightness-125',
          opens(c) && 'cursor-zoom-in',
        ]"
        :style="{ ...style(c), background: fill(c), zIndex: c.depth }"
        :title="`${c.node.rel}\n${formatBytes(c.node.size)}`"
        @mouseover.stop="emit('hover', c.node)"
        @click.stop="open(c)"
      >
        <span
          v-if="showLabel(c)"
          class="block px-1 text-[11px] leading-4 whitespace-nowrap overflow-hidden text-ellipsis pointer-events-none"
          :class="c.node.is_dir ? 'text-fg' : isGroup(c.node) ? 'text-fg-dim' : 'text-on-swatch'"
        >{{ c.node.name }}</span>
      </div>
    </div>
    <div
      v-if="highlightCell"
      class="absolute pointer-events-none outline-2 -outline-offset-2 outline-accent"
      :style="{ ...style(highlightCell), zIndex: MAX_DEPTH + 2 }"
    ></div>
  </div>
</template>
