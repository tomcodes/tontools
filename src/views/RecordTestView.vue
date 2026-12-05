<script setup lang="ts">
import { FolderSearch, Mic, Play, RefreshCw, Square } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import NoteInput from "../components/NoteInput.vue";
import { api } from "../api";
import { noteName } from "../format";
import { shortName } from "../stores/midi";
import { useRecordTestStore, VELOCITIES } from "../stores/recordTest";

const store = useRecordTestStore();
onMounted(store.init);

const CHANNELS = Array.from({ length: 16 }, (_, i) => i + 1);

const fmtDb = (v: number | null) => (v === null ? "silence" : `${v.toFixed(1)} dBFS`);
const fmtMs = (v: number | null) => (v === null ? "no sound" : `${Math.round(v)} ms`);

/** Mean delay between a note sent and its sound, over the notes heard. */
const meanOnset = computed(() => {
  const heard = store.result?.notes.map((n) => n.onset_ms).filter((v): v is number => v !== null) ?? [];
  return heard.length ? heard.reduce((a, b) => a + b, 0) / heard.length : null;
});
const nothingHeard = computed(() => !!store.result && store.result.notes.every((n) => n.onset_ms === null));

/** Why the Record button is greyed out, in plain words (null when it is not). */
const blocked = computed(() => {
  if (store.running) return null;
  if (!store.outputs.length) return "No MIDI output found: plug in a MIDI interface, then Refresh devices.";
  if (!store.midiOut) return "Choose the MIDI output the instrument is connected to.";
  if (!store.outputs.includes(store.midiOut)) return `${shortName(store.midiOut)} is not connected: plug it in, then Refresh devices.`;
  return null;
});
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-95 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>Hardware instrument</h3>
          <div class="text-fg-dim">
            Checks that Tontools can play a hardware synth over MIDI and record its sound: one note at velocities {{ VELOCITIES.join(", ") }}.
            For a VST, use New Multi-sample.
          </div>
          <ol class="m-0 pl-5 flex flex-col gap-1.5 leading-normal list-decimal marker:text-fg-dim">
            <li>Connect a MIDI interface to the instrument's MIDI in, and choose it as the MIDI output.</li>
            <li>Connect the instrument's audio out to your sound card, and choose that audio input.</li>
            <li>Click Record test, then read the levels and listen to the recording.</li>
          </ol>
          <div class="field">
            <label>MIDI output</label>
            <select class="w-55" v-model="store.midiOut">
              <option :value="null" disabled>{{ store.outputs.length ? "Choose…" : "No MIDI output found" }}</option>
              <option v-for="o in store.outputs" :key="o" :value="o">{{ shortName(o) }}</option>
              <option v-if="store.midiOut && !store.outputs.includes(store.midiOut)" :value="store.midiOut" disabled>{{ shortName(store.midiOut) }} (not found)</option>
            </select>
          </div>
          <div class="field">
            <label>MIDI channel</label>
            <select class="w-55" v-model.number="store.channel">
              <option v-for="c in CHANNELS" :key="c" :value="c">{{ c }}</option>
            </select>
          </div>
          <div class="field">
            <label>Audio input</label>
            <select class="w-55" v-model="store.audioIn">
              <option :value="null">System default</option>
              <option v-for="i in store.inputs.filter((i) => !i.is_default)" :key="i.name" :value="i.name">{{ i.name }}</option>
            </select>
          </div>
          <button class="self-start" :disabled="store.running" @click="store.refresh"><RefreshCw class="icon" />Refresh devices</button>
        </div>

        <div class="panel flex flex-col gap-2.5">
          <h3>Test</h3>
          <div class="field">
            <label>Note</label>
            <NoteInput v-model="store.note" />
          </div>
          <div class="field">
            <label>Note held</label>
            <span><input type="number" v-model.number="store.noteSecs" min="0.1" max="30" step="0.5" /><span class="unit">s</span></span>
          </div>
          <div class="field">
            <label>Silence after</label>
            <span><input type="number" v-model.number="store.gapSecs" min="0.2" max="30" step="0.5" /><span class="unit">s</span></span>
          </div>
          <div class="text-fg-dim tabular-nums">{{ store.totalSecs.toFixed(1) }} s of recording, the first second silent to measure the noise.</div>
          <div class="flex gap-2.5 items-center mt-1">
            <button class="primary" :disabled="!store.ready" @click="store.start"><Mic class="icon" />Record test</button>
          </div>
          <div class="msg msg-warn" v-if="blocked">{{ blocked }}</div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

        <div class="panel flex flex-col gap-1.5" v-if="store.running">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums">
            <template v-if="store.progress">{{ store.progress.phase }} · {{ store.progress.elapsed.toFixed(1) }} / {{ store.progress.total.toFixed(1) }} s</template>
            <template v-else>Starting…</template>
          </div>
        </div>

        <template v-if="store.result">
          <div class="msg msg-warn" v-if="nothingHeard">
            No sound came back. Check that the instrument receives on channel {{ store.channel }} and that its audio output reaches {{ store.result.audio_in }}.
          </div>
          <div class="msg msg-err" v-if="store.result.clipped">The input clipped: turn the input gain down (or the instrument's volume).</div>
          <div class="msg msg-err" v-if="store.result.input_errors">
            The audio input reported {{ store.result.input_errors }} error(s): some audio was lost, the recording has gaps.
          </div>
          <div class="msg msg-warn" v-if="store.result.rate !== 48000">
            Recorded at {{ store.result.rate }} Hz: the input does not offer 48 kHz, which the Tonverk needs. Set the sound card to 48 kHz.
          </div>

          <div class="grid grid-cols-3 gap-3">
            <div class="stat">
              <div class="stat-value">{{ fmtDb(store.result.noise_peak_db) }}</div>
              <div class="stat-label">noise floor, peak (RMS {{ fmtDb(store.result.noise_rms_db) }})</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ fmtDb(store.result.peak_db) }}</div>
              <div class="stat-label">loudest peak</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ fmtMs(meanOnset) }}</div>
              <div class="stat-label">from a note sent to its sound, on average</div>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>{{ noteName(store.note) }}, velocity by velocity</h3>
            <table class="table max-w-xl">
              <thead>
                <tr class="whitespace-nowrap"><th>Velocity</th><th class="num">Sent at</th><th class="num">Sound after</th><th class="num">Peak</th></tr>
              </thead>
              <tbody>
                <tr v-for="n in store.result.notes" :key="n.velocity">
                  <td class="tabular-nums">{{ n.velocity }}</td>
                  <td class="num">{{ n.sent_secs.toFixed(3) }} s</td>
                  <td class="num" :class="{ 'text-bad': n.onset_ms === null }">{{ fmtMs(n.onset_ms) }}</td>
                  <td class="num">{{ fmtDb(n.peak_db) }}</td>
                </tr>
              </tbody>
            </table>
            <div class="text-fg-dim">
              A note counts as sounding above {{ store.result.onset_threshold_db.toFixed(1) }} dBFS (−60 dBFS, or 6 dB above the noise floor when it is louder).
              The delay includes the MIDI interface, the instrument and the sound card.
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>Recording</h3>
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]">
              <span class="text-fg-dim">MIDI output</span><span>{{ shortName(store.result.midi_out) }}, channel {{ store.channel }}</span>
              <span class="text-fg-dim">Audio input</span><span>{{ store.result.audio_in }}</span>
              <span class="text-fg-dim">Format</span><span class="tabular-nums">{{ store.result.rate }} Hz · {{ store.result.channels }} channel(s) · {{ store.result.sample_format }} · {{ store.result.secs.toFixed(1) }} s</span>
              <span class="text-fg-dim">File</span><span class="truncate tabular-nums" :title="store.result.path">{{ store.result.path }}</span>
            </div>
            <div class="flex gap-2.5">
              <button @click="api.playSample(store.result.path)"><Play class="icon" />Play</button>
              <button @click="api.stopPlayback()"><Square class="icon" />Stop</button>
              <button @click="revealItemInDir(store.result.path)"><FolderSearch class="icon" />Show the file</button>
            </div>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
