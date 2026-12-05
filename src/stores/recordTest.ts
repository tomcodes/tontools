import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { recordApi } from "../api";
import type { AudioInput, RecordTestParams, RecordTestProgress, RecordTestResult } from "../types";

/** The settings of the last test, remembered between sessions. */
const KEY = "tontools.recordTest";

interface Saved {
  midiOut: string | null;
  channel: number;
  audioIn: string | null;
  note: number;
  noteSecs: number;
  gapSecs: number;
}

const DEFAULTS: Saved = { midiOut: null, channel: 1, audioIn: null, note: 60, noteSecs: 1.5, gapSecs: 2 };

function load(): Saved {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return { ...DEFAULTS };
  }
}

/** Velocities the note is played at (record.rs `VELOCITIES`). */
export const VELOCITIES = [40, 80, 127];
/** Silence before the first note (record.rs `PRE_ROLL_SECS`). */
const PRE_ROLL_SECS = 1;

/** Record Test: a note played on a MIDI output while an audio input is recorded (src-tauri/src/record.rs). */
export const useRecordTestStore = defineStore("recordTest", () => {
  const saved = load();
  const outputs = ref<string[]>([]);
  const inputs = ref<AudioInput[]>([]);
  const midiOut = ref<string | null>(saved.midiOut);
  const channel = ref(saved.channel);
  /** null = the system's default input. */
  const audioIn = ref<string | null>(saved.audioIn);
  const note = ref(saved.note);
  const noteSecs = ref(saved.noteSecs);
  const gapSecs = ref(saved.gapSecs);
  const running = ref(false);
  const progress = ref<RecordTestProgress | null>(null);
  const result = ref<RecordTestResult | null>(null);
  const error = ref<string | null>(null);
  let listening = false;

  watch([midiOut, channel, audioIn, note, noteSecs, gapSecs], () => {
    const s: Saved = { midiOut: midiOut.value, channel: channel.value, audioIn: audioIn.value, note: note.value, noteSecs: noteSecs.value, gapSecs: gapSecs.value };
    localStorage.setItem(KEY, JSON.stringify(s));
  });

  const totalSecs = computed(() => PRE_ROLL_SECS + VELOCITIES.length * ((noteSecs.value || 0) + (gapSecs.value || 0)));
  const percent = computed(() => {
    const p = progress.value;
    return p && p.total > 0 ? Math.min(100, Math.round((p.elapsed / p.total) * 100)) : 0;
  });
  const ready = computed(() => !!midiOut.value && outputs.value.includes(midiOut.value) && !running.value);

  async function refresh() {
    try {
      [outputs.value, inputs.value] = await Promise.all([recordApi.midiOutputs(), recordApi.audioInputs()]);
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
    if (!midiOut.value && outputs.value.length === 1) midiOut.value = outputs.value[0];
    if (audioIn.value && !inputs.value.some((i) => i.name === audioIn.value)) audioIn.value = null;
  }

  async function init() {
    if (!listening) {
      listening = true;
      await recordApi.onProgress((p) => {
        progress.value = p;
      });
      await recordApi.onDone((d) => {
        running.value = false;
        progress.value = null;
        if (d.kind === "finished") result.value = d;
        else error.value = d.message;
      });
    }
    await refresh();
  }

  async function start() {
    if (!midiOut.value || running.value) return;
    const params: RecordTestParams = {
      midi_out: midiOut.value,
      channel: channel.value,
      audio_in: audioIn.value,
      note: note.value,
      note_secs: noteSecs.value,
      gap_secs: gapSecs.value,
    };
    error.value = null;
    result.value = null;
    running.value = true;
    try {
      await recordApi.start(params);
    } catch (e) {
      running.value = false;
      error.value = String(e);
    }
  }

  return { outputs, inputs, midiOut, channel, audioIn, note, noteSecs, gapSecs, running, progress, result, error, totalSecs, percent, ready, init, refresh, start };
});
