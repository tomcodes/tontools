import { ref } from "vue";
import type { ToolId } from "./tools";

export type Screen = "home" | ToolId;

/** The screen shown: Home or a tool. Shared so a view can send to another tool (Health Check → the tool that fixes a finding). */
export const screen = ref<Screen>("home");

export function openTool(id: ToolId) {
  screen.value = id;
}

export function goHome() {
  screen.value = "home";
}
