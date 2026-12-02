import { ref } from "vue";
import { api } from "./api";

/**
 * What is printed on each physical key (`KeyboardEvent.code`, named after QWERTY), for the keyboard
 * drawn in Samples. Sources, best first:
 * 1. the keys pressed anywhere in the app (`e.key` without modifiers), kept in localStorage;
 * 2. `navigator.keyboard.getLayoutMap()`, the exact layout (Chromium only: Windows' WebView2);
 * 3. the layout the desktop is set to (`keyboard_layout`: KDE / GNOME settings on Linux), mapped to
 *    AZERTY / QWERTZ / QWERTY labels; layouts not listed below count as unknown;
 * 4. the interface language: French → AZERTY, else QWERTY.
 */

const STORAGE_KEY = "tontools.keyLabels";

const AZERTY: Record<string, string> = { KeyA: "Q", KeyQ: "A", KeyW: "Z", KeyZ: "W", Semicolon: "M", KeyM: "," };
const QWERTZ: Record<string, string> = { KeyY: "Z", KeyZ: "Y", Semicolon: "Ö" };
const QWERTY: Record<string, string> = { Semicolon: ";" };

/** XKB layouts whose letter keys sit where these tables say. */
const BY_LAYOUT: Record<string, Record<string, string>> = {
  fr: AZERTY,
  be: AZERTY,
  de: QWERTZ,
  at: QWERTZ,
  ch: QWERTZ,
  us: QWERTY,
  gb: QWERTY,
  ie: QWERTY,
  es: QWERTY,
  it: QWERTY,
  pt: QWERTY,
  nl: QWERTY,
  dk: QWERTY,
  no: QWERTY,
  se: QWERTY,
  fi: QWERTY,
};
/** Variants that move the letters (bépo, Dvorak, Colemak…): the table would be wrong. */
const MOVED = /bepo|dvorak|colemak|workman|ergol|neo|qwerty|qwertz/i;

function tableFor(layout: string | null): Record<string, string> | null {
  if (!layout) return null;
  const m = /^([a-z]+)(?:\((.*)\))?$/.exec(layout.trim().toLowerCase());
  if (!m) return null;
  if (m[2] && MOVED.test(m[2])) return null;
  return BY_LAYOUT[m[1]] ?? null;
}

function loadLearnt(): Record<string, string> {
  try {
    const v = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

const learnt = ref<Record<string, string>>(loadLearnt());
const layoutMap = ref<Map<string, string> | null>(null);
const systemTable = ref<Record<string, string> | null>(null);
const languageTable = navigator.language.toLowerCase().startsWith("fr") ? AZERTY : QWERTY;

/** The label of a physical key. */
export function keyLabel(code: string): string {
  const fromMap = layoutMap.value?.get(code);
  return (
    learnt.value[code] ??
    (fromMap ? fromMap.toUpperCase() : undefined) ??
    (systemTable.value ?? languageTable)[code] ??
    code.replace(/^Key/, "")
  );
}

/** Learns the character a key types, from a key press without modifiers. */
export function learnKey(e: KeyboardEvent) {
  if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
  if (e.key.length !== 1 || e.key === " " || !/^(Key[A-Z]|Semicolon)$/.test(e.code)) return;
  const label = e.key.toUpperCase();
  if (learnt.value[e.code] === label) return;
  learnt.value = { ...learnt.value, [e.code]: label };
  localStorage.setItem(STORAGE_KEY, JSON.stringify(learnt.value));
}

/** Starts learning from every key press and asks for the layout. Called once at startup. */
export function initKeyboardLayout() {
  window.addEventListener("keydown", learnKey, true);
  const kb = (navigator as Navigator & { keyboard?: { getLayoutMap?: () => Promise<Map<string, string>> } }).keyboard;
  kb?.getLayoutMap?.()
    .then((m) => (layoutMap.value = new Map(m)))
    .catch(() => {});
  api
    .keyboardLayout()
    .then((l) => (systemTable.value = tableFor(l)))
    .catch(() => {});
}
