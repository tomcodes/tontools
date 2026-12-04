import { ref } from "vue";

const KEY = "tontools.experimental";

/** Experimental tools (built, not yet checked on the device) are shown on Home in a development build,
 * or once unlocked: Alt + click on the version number in About, again to hide them. Kept in localStorage. */
export const experimentalUnlocked = ref(localStorage.getItem(KEY) === "1");

export const showExperimental = () => import.meta.env.DEV || experimentalUnlocked.value;

export function toggleExperimental() {
  experimentalUnlocked.value = !experimentalUnlocked.value;
  if (experimentalUnlocked.value) localStorage.setItem(KEY, "1");
  else localStorage.removeItem(KEY);
}
