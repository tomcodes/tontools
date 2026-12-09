import { defineStore } from "pinia";
import { reactive, ref } from "vue";
import { api } from "../api";
import type { VelocityCurve } from "../types";

/** The MIDI input device chosen, remembered between sessions. */
const KEY = "tontools.midiInput";
/** How the velocity sets the level of the notes, remembered between sessions. */
const CURVE_KEY = "tontools.velocityToVolume";
const CURVES: VelocityCurve[] = ["off", "log", "lin", "exp"];

/** A port name as shown: without ALSA's client prefix ("nanoKEY2:") and port numbers (" 20:0"). */
export function shortName(name: string): string {
  const noNumbers = name.replace(/ \d+:\d+$/, "");
  const colon = noNumbers.indexOf(":");
  return colon > 0 ? noNumbers.slice(colon + 1) : noNumbers;
}

/** MIDI input: one device at a time, its notes play the preset armed in Samples (src-tauri/src/midi_in.rs). */
export const useMidiStore = defineStore("midi", () => {
  const inputs = ref<string[]>([]);
  /** The device open now (full name), null when none is. */
  const current = ref<string | null>(null);
  /** The device chosen by the user, opened again when it comes back. */
  const wanted = ref<string | null>(localStorage.getItem(KEY));
  const error = ref<string | null>(null);
  /** Notes held on the MIDI keyboard, to light the on-screen keys. */
  const notes = reactive(new Set<number>());
  /** Bumped on every note, for the activity light. */
  const activity = ref(0);
  const stored = localStorage.getItem(CURVE_KEY) as VelocityCurve | null;
  /** How the velocity of each note sets its level (the velocity layer it picks aside). */
  const velocityCurve = ref<VelocityCurve>(stored && CURVES.includes(stored) ? stored : "lin");
  let started = false;
  let poll: ReturnType<typeof setInterval> | null = null;

  async function refresh() {
    try {
      inputs.value = await api.listMidiInputs();
      error.value = null;
    } catch (e) {
      inputs.value = [];
      error.value = String(e);
    }
    // The chosen device is back (plugged in after launch): open it.
    if (wanted.value && !current.value && inputs.value.some((n) => shortName(n) === shortName(wanted.value!))) await open(wanted.value, false);
  }

  /** Opens `name`, or closes the input with null. `remember`: the user's choice, kept for next time. */
  async function open(name: string | null, remember = true) {
    notes.clear();
    if (remember) {
      wanted.value = name;
      if (name) localStorage.setItem(KEY, name);
      else localStorage.removeItem(KEY);
    }
    try {
      current.value = await api.openMidiInput(name);
      error.value = null;
    } catch (e) {
      current.value = null;
      error.value = String(e);
    }
    watchForDevice();
  }

  /** While the chosen device is missing, look for it every few seconds. */
  function watchForDevice() {
    const missing = !!wanted.value && !current.value;
    if (missing && !poll) poll = setInterval(refresh, 3000);
    if (!missing && poll) {
      clearInterval(poll);
      poll = null;
    }
  }

  async function init() {
    if (started) return;
    started = true;
    await api.onMidiNote((n) => {
      activity.value++;
      if (n.note === null) notes.clear();
      else if (n.velocity > 0) notes.add(n.note);
      else notes.delete(n.note);
    });
    await api.setVelocityCurve(velocityCurve.value).catch(() => {});
    current.value = await api.currentMidiInput().catch(() => null);
    await refresh();
    watchForDevice();
  }

  async function setVelocityCurve(curve: VelocityCurve) {
    velocityCurve.value = curve;
    localStorage.setItem(CURVE_KEY, curve);
    await api.setVelocityCurve(curve);
  }

  return { inputs, current, wanted, error, notes, activity, velocityCurve, init, refresh, open, setVelocityCurve };
});
