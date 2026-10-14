// Colour theme: "system" follows the OS, "dark" and "light" are forced through `data-theme` on
// <html>. The choice is kept in localStorage; index.html applies it before the first paint.

import { ref } from "vue";

export type Theme = "system" | "dark" | "light";
export const THEMES: Theme[] = ["system", "dark", "light"];
const KEY = "tontools.theme";

function stored(): Theme {
  try {
    const v = localStorage.getItem(KEY);
    return v === "dark" || v === "light" ? v : "system";
  } catch {
    return "system";
  }
}

export const theme = ref<Theme>(stored());

export function applyTheme(t: Theme) {
  theme.value = t;
  const root = document.documentElement;
  if (t === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", t);
  try {
    if (t === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, t);
  } catch {
    // Storage unavailable: the theme still applies for this session.
  }
}

/** System → dark → light → system. */
export function nextTheme(): Theme {
  return THEMES[(THEMES.indexOf(theme.value) + 1) % THEMES.length];
}
