<script setup lang="ts">
import { Info } from "lucide-vue-next";

/** An ⓘ that shows `text` in a bubble on hover or keyboard focus. The webview does not reliably show
 * native `title` tooltips (WebKitGTK on Linux), so the bubble is drawn here. */
defineProps<{ text: string }>();
</script>

<template>
  <span class="group relative inline-flex shrink-0 cursor-help text-fg-dim outline-none" tabindex="0" :aria-label="text">
    <Info class="icon group-hover:text-fg group-focus:text-fg" />
    <span
      class="invisible opacity-0 group-hover:visible group-hover:opacity-100 group-focus:visible group-focus:opacity-100 transition-opacity absolute z-50 top-full left-1/2 -translate-x-1/2 mt-1.5 w-max max-w-90 px-2.5 py-1.5 rounded-[4px] border border-line bg-bg-3 text-fg text-[12px] leading-snug font-normal normal-case tracking-normal whitespace-normal text-left shadow-lg pointer-events-none"
    >
      {{ text }}
    </span>
  </span>
</template>
