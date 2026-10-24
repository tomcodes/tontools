// Master volume of the whole app, set from the top bar. The slider position (0..100) and the mute
// are kept in localStorage; the audio thread gets a linear gain (see `Player::set_volume`).

import { ref, watch } from "vue";
import { api } from "./api";

const KEY = "tontools.volume";

function stored(): { level: number; muted: boolean } {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "");
    if (typeof v?.level === "number") return { level: Math.min(100, Math.max(0, v.level)), muted: !!v.muted };
  } catch {
    // Nothing saved yet, or storage unavailable.
  }
  return { level: 80, muted: false };
}

const initial = stored();
/** Slider position, 0..100. */
export const level = ref(initial.level);
export const muted = ref(initial.muted);

/** Slider position → gain: squared, so the travel feels even to the ear (half way ≈ −12 dB). */
const gainOf = (lvl: number, mute: boolean) => (mute ? 0 : (lvl / 100) ** 2);

export function applyVolume() {
  api.setMasterVolume(gainOf(level.value, muted.value)).catch(() => {});
}

watch([level, muted], () => {
  applyVolume();
  try {
    localStorage.setItem(KEY, JSON.stringify({ level: level.value, muted: muted.value }));
  } catch {
    // Storage unavailable: the volume still applies for this session.
  }
});
