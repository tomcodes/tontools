<script setup lang="ts">
import { Check, FileAudio, FolderOpen, FolderSearch, Pencil, Plus, RotateCcw, Save, Scissors, SlidersHorizontal, Trash2 } from "lucide-vue-next";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useGenerateStore } from "../stores/generate";
import { useSliceStore } from "../stores/slice";
import { useNormalizeStore } from "../stores/normalize";
import { useCardStore } from "../stores/card";
import { useEditStore } from "../stores/edit";
import { openTool } from "../nav";
import { CARD_FOLDER, useMultisampleStore, type Step } from "../stores/multisample";
import DragFile from "../components/DragFile.vue";
import DropZone from "../components/DropZone.vue";
import ExportFolder from "../components/ExportFolder.vue";
import SlotGrid from "../components/SlotGrid.vue";
import NoteInput from "../components/NoteInput.vue";
import KeyRangePiano from "../components/KeyRangePiano.vue";
import VelocityChart from "../components/VelocityChart.vue";
import TimingChart from "../components/TimingChart.vue";
import { formatDuration, noteName } from "../format";
import type { Job, RenderCandidate } from "../types";

const store = useMultisampleStore();
const settings = useGenerateStore();
const slice = useSliceStore();
const normalize = useNormalizeStore();
const formatGain = (db: number) => `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
const card = useCardStore();
onMounted(store.init);

const STEPS: { id: Step; label: string }[] = [
  { id: "settings", label: "Settings" },
  { id: "render", label: "Render in your DAW" },
  { id: "slice", label: "Slice" },
];
const stepIndex = computed(() => STEPS.findIndex((s) => s.id === store.step));
/** Settings: a new multi-sample, or the open one while it is not sliced. Render and slice: an open one, or the
 * one taken back to Settings (reopened unchanged). */
const reachable = (s: Step) =>
  s === "settings" ? !store.job?.sliced : !!store.job || !!store.editing;

function goTo(s: Step) {
  if (s === store.step) return;
  if (s === "settings") return store.editSettings();
  if (store.editing) store.open(store.editing);
  store.step = s;
}

/** The multi-sample's own size, at most: every slot's window (slicing then trims the silences). */
const multisampleGb = computed(() => {
  const p = plan.value;
  if (!p) return 0;
  const window = 0.05 + p.params.note_len + p.params.release + 0.3;
  return (p.sample_count * window * 48000 * 2 * 3) / 1e9;
});

/** The plan shown on the right: the open job's, else the one the settings give. */
const plan = computed(() => store.job?.plan ?? settings.plan);
const sliced = computed(() => !!slice.summary);
/** A step shows as done: before the current one, or every step of a sliced multi-sample. */
const done = (i: number, s: Step) => !!store.job?.sliced || i < stepIndex.value || (s === "slice" && sliced.value);

async function openInEdit(path: string) {
  await useEditStore().load(path);
  openTool("edit");
}

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
/** The WAV loaded is the one the export folder gave (not one dropped since). */
const pickedUpNow = computed(() => !!slice.wav && slice.wav.path === store.pickedUp?.path);
const folderOf = (p: string) => p.slice(0, Math.max(0, p.length - fileName(p).length - 1));
/** "at 14:32" today, else with the day. */
function time(secs: number): string {
  const d = new Date(secs * 1000);
  const t = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? `at ${t}` : `on ${d.toLocaleDateString(undefined, { day: "numeric", month: "short" })} at ${t}`;
}
/** Now, moved every 15 s so "2 min ago" stays true. */
const now = ref(Date.now() / 1000);
let clock: ReturnType<typeof setInterval> | null = null;
onMounted(() => (clock = setInterval(() => (now.value = Date.now() / 1000), 15_000)));
onUnmounted(() => clock && clearInterval(clock));
/** "just now", "5 min ago", "2 h ago", else the day and time. */
function ago(secs: number): string {
  const d = now.value - secs;
  if (d < 60) return "just now";
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 6 * 3600) return `${Math.floor(d / 3600)} h ${Math.floor((d % 3600) / 60)} min ago`;
  return time(secs);
}
/** When the loaded WAV was written, from the export folder's listing (null for a file from elsewhere). */
const loadedModified = computed(() => {
  const p = slice.wav?.path;
  if (!p) return null;
  if (pickedUpNow.value) return store.pickedUp!.modified;
  return store.renders.find((c) => c.path === p)?.modified ?? null;
});
/** The loaded WAV reaches the last note-off. */
const lengthFits = computed(() => !!slice.wav && slice.wav.duration_secs + 1e-6 >= store.minRenderSecs);
/** The export folder's WAVs but the one loaded. */
const otherRenders = computed(() => store.renders.filter((c) => c.path !== slice.wav?.path));
function verdictText(c: RenderCandidate): string {
  switch (c.verdict) {
    case "render":
      return "The newest render that fits";
    case "older_render":
      return "Fits too, but a newer one does";
    case "before_job":
      return "Written before this multi-sample was saved";
    case "writing":
      return "Still being written";
    case "too_short":
      return "Too short: ends before the last note";
    case "unreadable":
      return "Cannot be read as a WAV";
  }
}
const date = (secs: number) => new Date(secs * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

async function removeJob(j: Job) {
  const text = j.sliced
    ? `Remove "${j.name}" from the history? Its settings and MIDI file are deleted; the multi-sample itself is not touched.`
    : `Drop "${j.name}"? Its MIDI file and plan are deleted; a render already made can no longer be sliced.`;
  const ok = await ask(text, {
    title: "New Multi-sample",
    kind: "warning",
    okLabel: j.sliced ? "Remove" : "Drop it",
    cancelLabel: "Cancel",
  });
  if (ok) await store.remove(j);
}

async function pickFolder() {
  const dir = await open({ directory: true, title: "Folder that will hold the multi-sample's folder" });
  if (typeof dir === "string") store.customParent = dir;
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <!-- Multi-samples in progress, then the history -->
      <aside class="flex flex-col gap-2.5 w-64 shrink-0">
        <button class="primary justify-start" v-if="store.job || store.step !== 'settings'" @click="store.startNew()"><Plus class="icon" />New multi-sample</button>
        <div class="panel flex flex-col gap-2" v-for="list in [
          { title: 'In progress', jobs: store.inProgress, empty: 'None. A multi-sample waits here between its MIDI file and its render, even if Tontools is closed.' },
          { title: 'History', jobs: store.history, empty: 'The multi-samples you slice stay here, to reuse their settings or render them again.' },
        ]" :key="list.title">
          <h3>{{ list.title }}</h3>
          <div class="text-fg-dim text-[13px]" v-if="!list.jobs.length">{{ list.empty }}</div>
          <div
            v-for="j in list.jobs"
            :key="j.id"
            class="group flex items-center gap-2 px-2.5 py-2 rounded-md border cursor-pointer hover:bg-bg-3"
            :class="store.job?.id === j.id || store.editing?.id === j.id ? 'border-accent bg-bg-3' : 'border-line'"
            @click="store.open(j)"
          >
            <span class="flex flex-col min-w-0 flex-1">
              <span class="font-semibold truncate">{{ j.name }}</span>
              <span class="text-fg-dim text-[12px] truncate">{{ j.plan.sample_count }} samples · {{ date(j.sliced?.at ?? j.created) }}</span>
            </span>
            <button class="bg-transparent border-none p-1 text-fg-dim hover:bg-transparent hover:text-bad" :aria-label="j.sliced ? 'Remove' : 'Drop it'" @click.stop="removeJob(j)">
              <Trash2 class="icon" />
            </button>
          </div>
        </div>
      </aside>

      <div class="flex flex-col gap-4 min-w-0 flex-1">
        <!-- Steps -->
        <div class="flex items-center gap-2">
          <template v-for="(s, i) in STEPS" :key="s.id">
            <div v-if="i" class="h-px w-8 bg-line" />
            <button
              class="rounded-full px-3 py-1 gap-2"
              :class="store.step === s.id ? 'border-accent text-fg bg-bg-3' : 'text-fg-dim'"
              :disabled="!reachable(s.id)"
              @click="goTo(s.id)"
            >
              <span
                class="inline-flex items-center justify-center w-5 h-5 rounded-full text-[11px] tabular-nums"
                :class="done(i, s.id) ? 'bg-accent text-on-accent' : 'border border-line'"
              >
                <Check v-if="done(i, s.id)" class="w-3 h-3" /><template v-else>{{ i + 1 }}</template>
              </span>
              {{ s.label }}
            </button>
          </template>
          <span class="ml-3 font-semibold truncate" v-if="store.job">{{ store.job.name }}</span>
          <span class="ml-3 text-fg-dim truncate" v-else-if="store.editing">Changing the settings of <span class="text-fg font-semibold">{{ store.editing.name }}</span></span>
        </div>

        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>

        <div class="flex gap-5 items-start">
          <!-- A sliced multi-sample, from the history -->
          <div class="flex flex-col gap-2.5 min-w-0 w-90 shrink-0" v-if="store.step === 'summary' && store.job?.sliced">
            <div class="panel flex flex-col gap-2.5">
              <h3>Sliced {{ date(store.job.sliced.at) }}</h3>
              <div class="tabular-nums">
                {{ store.job.sliced.ok }} OK · {{ store.job.sliced.silence }} silent · {{ store.job.sliced.clipped }} clipped · {{ store.job.sliced.errors }} errors
              </div>
              <div class="text-fg-dim text-[13px] break-all">
                {{ store.job.sliced.elmulti_path }}
                <span class="text-warn" v-if="!store.job.elmulti_exists"> · no longer there</span>
              </div>
            </div>
            <div class="panel flex flex-col gap-2.5">
              <h3>Settings</h3>
              <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px] tabular-nums">
                <span class="text-fg-dim">Keys</span><span>{{ store.job.plan.params.low_note }} – {{ store.job.plan.params.high_note }}, every {{ store.job.plan.params.step }} semitones</span>
                <span class="text-fg-dim">Velocity layers</span><span>{{ store.job.plan.velocities.length }}, {{ store.job.plan.params.vel_min }} – {{ store.job.plan.params.vel_max }}, drive {{ Math.round(store.job.plan.params.drive ?? 0) }}</span>
                <span class="text-fg-dim">Note / release</span><span>{{ store.job.plan.params.note_len }} s / {{ store.job.plan.params.release }} s</span>
                <span class="text-fg-dim">Guard / pre-roll</span><span>{{ store.job.plan.params.guard }} s / {{ store.job.plan.params.pre_roll }} s</span>
                <span class="text-fg-dim">BPM</span><span>{{ store.job.plan.params.bpm }}</span>
              </div>
            </div>
            <div class="flex flex-col gap-1.5">
              <button class="primary justify-start" @click="store.reuse(store.job)"><SlidersHorizontal class="icon" />Reuse these settings</button>
              <button class="justify-start" @click="store.step = 'render'"><RotateCcw class="icon" />Render again</button>
              <button class="justify-start" v-if="store.job.elmulti_exists" @click="openInEdit(store.job.sliced.elmulti_path)"><Pencil class="icon" />Open in Edit</button>
            </div>
          </div>

          <!-- 1. Settings -->
          <div class="flex flex-col gap-2.5 min-w-0 w-90 shrink-0" v-if="store.step === 'settings' && settings.params">
            <div class="panel flex flex-col gap-2.5">
              <h3>Name</h3>
              <input type="text" v-model="store.name" placeholder="Keys IntGrand Close" @keydown.enter="store.create()" />
              <div class="text-fg-dim text-[13px]">The multi-sample's name on the Tonverk, and the MIDI clip's name in your DAW.</div>
              <div class="msg msg-err" v-if="settings.error">{{ settings.error }}</div>
              <div class="flex">
                <button class="primary" :disabled="!settings.plan || !store.name.trim() || store.busy" @click="store.create()">
                  <Save class="icon" />Save and render in your DAW
                </button>
              </div>
              <div class="text-fg-dim text-[13px]" v-if="store.editing">
                Saving makes a new MIDI file and replaces the one of “{{ store.editing.name }}”: drag the new one into your DAW.
              </div>
            </div>
            <div class="panel flex flex-col gap-2.5">
              <h3>Presets</h3>
              <div class="field">
                <label>Preset</label>
                <select class="w-55" :value="settings.selectedPreset" @change="settings.applyPreset(($event.target as HTMLSelectElement).value)">
                  <option value="" disabled>Custom</option>
                  <optgroup label="Built-in">
                    <option v-for="p in settings.presets.filter((p) => p.builtin)" :key="p.name" :value="p.name">{{ p.name }}</option>
                  </optgroup>
                  <optgroup label="Mine" v-if="settings.presets.some((p) => !p.builtin)">
                    <option v-for="p in settings.presets.filter((p) => !p.builtin)" :key="p.name" :value="p.name">{{ p.name }}</option>
                  </optgroup>
                </select>
              </div>
              <div class="field">
                <label>Save as</label>
                <span class="flex items-center gap-1.5">
                  <input type="text" class="w-[150px]" v-model="settings.presetName" placeholder="Preset name" @keydown.enter="settings.savePreset()" />
                  <button :disabled="!settings.presetName.trim()" @click="settings.savePreset()"><Save class="icon" />Save</button>
                </span>
              </div>
              <div class="flex gap-2.5 items-center" v-if="settings.selectedPreset && !settings.selectedIsBuiltin">
                <button @click="settings.deletePreset(settings.selectedPreset)"><Trash2 class="icon" />Delete “{{ settings.selectedPreset }}”</button>
              </div>
              <div class="msg msg-err" v-if="settings.presetError">{{ settings.presetError }}</div>
            </div>
            <div class="panel flex flex-col gap-2.5">
              <h3>Key Range</h3>
              <div class="field"><label>Low Key</label><NoteInput v-model="settings.params.low_note" /></div>
              <div class="field"><label>High Key</label><NoteInput v-model="settings.params.high_note" /></div>
              <div class="field"><label>Step (semitones)</label><input type="number" min="1" max="24" v-model.number="settings.params.step" /></div>
              <div class="text-fg-dim text-[13px]">Type a note such as A0 or C#4 (C4 = middle C, MIDI 60), or drag on the keyboard.</div>
            </div>
            <div class="panel flex flex-col gap-2.5">
              <h3>Velocity Layers</h3>
              <div class="field"><label>Layers</label><input type="number" min="1" max="32" v-model.number="settings.params.layers" /></div>
              <div class="field">
                <label>Velocity Min / Max</label>
                <span class="flex items-center gap-1.5">
                  <input type="number" min="1" max="127" v-model.number="settings.params.vel_min" />
                  <input type="number" min="1" max="127" v-model.number="settings.params.vel_max" />
                </span>
              </div>
              <div class="field">
                <label>Drive</label>
                <span class="flex items-center gap-2">
                  <input type="range" class="w-[130px] accent-accent" min="-100" max="100" step="1" v-model.number="settings.params.drive" @dblclick="settings.params.drive = 0" />
                  <input type="number" class="w-[64px]" min="-100" max="100" v-model.number="settings.params.drive" />
                </span>
              </div>
              <VelocityChart
                v-model:min="settings.params.vel_min"
                v-model:max="settings.params.vel_max"
                v-model:drive="settings.params.drive"
                :layers="settings.params.layers"
              />
            </div>
            <div class="panel flex flex-col gap-2.5">
              <h3>Timing</h3>
              <TimingChart
                v-model:pre-roll="settings.params.pre_roll"
                v-model:note-len="settings.params.note_len"
                v-model:release="settings.params.release"
                v-model:guard="settings.params.guard"
                :count="settings.plan?.sample_count"
              />
              <div class="field"><label>Note Length</label><span><input type="number" min="0.1" step="0.5" v-model.number="settings.params.note_len" /><span class="unit">s</span></span></div>
              <div class="field"><label>Release</label><span><input type="number" min="0" step="0.1" v-model.number="settings.params.release" /><span class="unit">s</span></span></div>
              <div class="field"><label>Guard</label><span><input type="number" min="0" step="0.1" v-model.number="settings.params.guard" /><span class="unit">s</span></span></div>
              <div class="field"><label>Pre-roll</label><span><input type="number" min="0" step="0.1" v-model.number="settings.params.pre_roll" /><span class="unit">s</span></span></div>
              <div class="field"><label>BPM</label><span><input type="number" min="20" max="300" v-model.number="settings.params.bpm" /><span class="unit"></span></span></div>
              <div class="text-fg-dim text-[13px]">The BPM only has to match your DAW project's tempo: the durations are in seconds whatever it is.</div>
            </div>
          </div>

          <!-- 2. Render in the DAW -->
          <div class="flex flex-col gap-2.5 min-w-0 w-90 shrink-0" v-if="store.step === 'render' && store.job">
            <div class="panel flex flex-col gap-3">
              <h3>Render in your DAW</h3>
              <ol class="m-0 pl-5 flex flex-col gap-2.5 leading-normal list-decimal marker:text-fg-dim">
                <li>Set your DAW project to <b>{{ store.job.plan.params.bpm }} BPM</b>.</li>
                <li>
                  Drag the MIDI file onto a MIDI track holding the instrument to sample.
                  <div class="mt-2 flex flex-col gap-1.5">
                    <DragFile :path="store.job.midi_path" :label="fileName(store.job.midi_path)" />
                    <button class="justify-start" @click="revealItemInDir(store.job.midi_path)"><FolderSearch class="icon" />Show the file instead</button>
                  </div>
                </li>
                <li>
                  Select the whole clip, from its start to its end (at least <b>{{ formatDuration(store.job.plan.total_secs) }}</b>).
                  A short, very quiet note at the top of the keyboard marks the end so the last release is not cut: it stays out of the samples.
                </li>
                <li>Export the selection as audio at <b>48 kHz</b>, 24-bit, into the export folder below.</li>
              </ol>
              <ExportFolder />
              <div class="text-fg-dim text-[13px]">The render can take a while: Tontools can be closed meanwhile, this multi-sample stays under In progress.</div>
              <div class="flex mt-1">
                <button v-if="store.exportDir" @click="store.step = 'slice'"><Scissors class="icon" />Drop the render instead</button>
                <button v-else class="primary" @click="store.step = 'slice'"><Scissors class="icon" />I have the render</button>
              </div>
            </div>
          </div>

          <!-- 3. Slice -->
          <div class="flex flex-col gap-2.5 min-w-0 w-90 shrink-0" v-if="store.step === 'slice' && store.job">
            <div class="panel flex flex-col gap-2.5">
              <h3>Rendered WAV</h3>
              <!-- The WAV that will be sliced, in sight: where it comes from first, then its name, then the proof it is
                   the render (when it was written, how long it lasts against the plan). -->
              <div
                v-if="slice.wav"
                class="flex flex-col gap-1.5 border rounded-md bg-bg-3 px-3 py-2.5"
                :class="pickedUpNow ? 'border-accent' : 'border-line'"
              >
                <div class="flex items-center gap-1.5 text-[13px] font-semibold" :class="pickedUpNow ? 'text-accent' : 'text-fg-dim'">
                  <template v-if="pickedUpNow"><FolderSearch class="icon" />Found in your export folder</template>
                  <template v-else><FileAudio class="icon" />Chosen by you</template>
                </div>
                <div class="flex items-center gap-2 min-w-0">
                  <FileAudio class="icon text-accent shrink-0" />
                  <span class="font-semibold break-all">{{ fileName(slice.wav.path) }}</span>
                </div>
                <div class="text-[13px]" v-if="loadedModified !== null">
                  Written {{ ago(loadedModified) }}<span class="text-fg-dim" v-if="!ago(loadedModified).startsWith('on ')"> ({{ time(loadedModified) }})</span>
                </div>
                <div class="text-[13px] flex items-start gap-1.5" :class="lengthFits ? '' : 'text-warn'">
                  <Check class="icon shrink-0 mt-[2px] text-accent" v-if="lengthFits" />
                  <span>
                    Lasts <b>{{ formatDuration(slice.wav.duration_secs) }}</b>{{ " " }}<span class="text-fg-dim">(the render of this multi-sample: {{ formatDuration(store.job.plan.total_secs) }})</span>
                  </span>
                </div>
                <div class="text-fg-dim text-[12px] tabular-nums">
                  {{ slice.wav.sample_rate }} Hz · {{ slice.wav.channels }} ch · {{ slice.wav.bits_per_sample }}-bit
                </div>
                <div class="text-fg-dim text-[12px] break-all">in {{ folderOf(slice.wav.path) }}</div>
                <div class="msg" :class="`msg-${slice.renderCheck.level}`" v-if="slice.renderCheck">{{ slice.renderCheck.text }}</div>
                <div class="flex gap-2 flex-wrap">
                  <button class="justify-start" @click="revealItemInDir(slice.wav.path)"><FolderSearch class="icon" />Show the file</button>
                  <DropZone label="DAW render (48 kHz)" :extensions="['wav']" compact="Use another file…" @file="slice.loadWav" />
                </div>
              </div>
              <template v-else>
                <DropZone label="DAW render (48 kHz)" :extensions="['wav']" hint="The track exported from the start of the clip" @file="slice.loadWav" />
                <ExportFolder />
              </template>
              <!-- The other WAVs of the export folder, each with why it was not taken; a click takes it instead. -->
              <details v-if="otherRenders.length" class="border-t border-line pt-2">
                <summary class="cursor-pointer text-[13px] text-fg-dim hover:text-fg select-none">
                  {{ slice.wav ? "Other" : "" }} WAV files in the export folder ({{ otherRenders.length }})
                </summary>
                <div class="flex flex-col gap-0.5 mt-1.5 max-h-[40vh] overflow-auto">
                  <button
                    v-for="c in otherRenders"
                    :key="c.path"
                    class="justify-start text-left border-transparent bg-transparent"
                    :disabled="c.verdict === 'writing' || c.verdict === 'unreadable' || slice.running"
                    :title="c.path"
                    @click="slice.loadWav(c.path)"
                  >
                    <span class="flex flex-col min-w-0">
                      <span class="truncate">{{ fileName(c.path) }}</span>
                      <span class="text-[12px] text-fg-dim">
                        {{ ago(c.modified) }}<template v-if="c.duration_secs !== null"> · {{ formatDuration(c.duration_secs) }}</template>
                      </span>
                      <span class="text-[12px]" :class="c.verdict === 'render' ? 'text-accent' : 'text-fg-dim'">{{ verdictText(c) }}</span>
                      <span class="text-[12px] text-warn" v-if="c.sample_rate && c.sample_rate !== 48000">At {{ c.sample_rate / 1000 }} kHz: Slice needs 48 kHz</span>
                    </span>
                  </button>
                </div>
              </details>
            </div>
            <div class="panel flex flex-col gap-2.5">
              <h3>Multi-sample</h3>
              <input type="text" v-model="slice.name" :disabled="slice.running || sliced" />
              <div class="text-fg-dim text-[13px] break-all" v-if="store.parentDir">
                Into <span class="text-fg">{{ store.onCard ? `${card.label}: ${CARD_FOLDER}` : store.parentDir }}/{{ slice.safeName }}/</span>
              </div>
              <div class="msg msg-warn" v-else-if="!card.root">No SD card: pick a folder for the multi-sample.</div>
              <div class="msg msg-warn" v-else>The card is write-protected: pick a folder for the multi-sample.</div>
              <div class="flex gap-2 flex-wrap">
                <button :disabled="slice.running" @click="pickFolder"><FolderOpen class="icon" />Choose folder…</button>
                <button v-if="store.customParent && card.root && !card.readOnly" :disabled="slice.running" @click="store.customParent = null">Back to the card</button>
              </div>
              <label class="flex gap-2 items-start">
                <input type="checkbox" class="mt-[3px]" v-model="slice.normalize" :disabled="slice.running || sliced" />
                <span>
                  Normalize the samples
                  <span class="block text-fg-dim text-[12px]">
                    {{ normalize.mode === "whole" ? "One gain for everything" : "The loudest note of each velocity layer" }} brought to
                    {{ normalize.options.target_db.toFixed(1) }} dBFS, as set in Edit's Normalize.
                  </span>
                </span>
              </label>
              <div class="flex mt-1">
                <button class="primary" :disabled="!slice.ready || !store.parentDir || sliced" @click="store.startSlice()">
                  <Scissors class="icon" />{{
                    slice.normalizing
                      ? `${slice.normalizing.phase === "Measuring" ? "Measuring" : "Normalizing"} ${slice.normalizing.done} / ${slice.normalizing.total}`
                      : slice.running
                        ? `Slicing ${slice.done} / ${slice.total}`
                        : "Slice"
                  }}
                </button>
              </div>
              <div class="msg msg-err" v-if="slice.error">{{ slice.error }}</div>
              <div class="msg msg-ok flex flex-col gap-1" v-if="slice.summary">
                <div>{{ slice.summary.ok }} OK · {{ slice.summary.silence }} silent · {{ slice.summary.clipped }} clipped · {{ slice.summary.errors }} errors</div>
                <div v-if="slice.summary.normalize_gain_db">
                  Normalized: {{ formatGain(slice.summary.normalize_gain_db[0]) }}<template v-if="slice.summary.normalize_gain_db[1] !== slice.summary.normalize_gain_db[0]"> to {{ formatGain(slice.summary.normalize_gain_db[1]) }}</template>
                </div>
                <div class="tabular-nums break-all">{{ slice.summary.elmulti_path }}</div>
              </div>
              <div class="msg msg-warn" v-if="slice.summary?.normalize_error">Not normalized: {{ slice.summary.normalize_error }}</div>
              <button class="justify-start" v-if="sliced" @click="store.startNew()"><Plus class="icon" />New multi-sample</button>
            </div>
          </div>

          <!-- The plan -->
          <div class="flex flex-col gap-2.5 min-w-0 flex-1" v-if="plan">
            <div class="grid grid-cols-3 gap-3">
              <div class="stat">
                <div class="stat-value">{{ plan.sample_count }}</div>
                <div class="stat-label">samples · {{ plan.pitches.length }} keys × {{ plan.velocities.length }} layers</div>
              </div>
              <div class="stat">
                <div class="stat-value">{{ formatDuration(plan.total_secs) }}</div>
                <div class="stat-label">render length ({{ (plan.total_secs / 60).toFixed(1) }} min) · WAV ≈ {{ plan.size_gb.toFixed(1) }} GB</div>
              </div>
              <div class="stat">
                <div class="stat-value">≈ {{ multisampleGb.toFixed(2) }} GB</div>
                <div class="stat-label">multi-sample at most, less once silences are trimmed</div>
              </div>
            </div>
            <div class="panel flex flex-col gap-2" v-if="store.step === 'settings' && settings.params">
              <h3 class="flex items-baseline gap-2">
                Key Range
                <span class="text-fg-dim normal-case tracking-normal font-normal tabular-nums">
                  {{ noteName(settings.params.low_note) }} – {{ noteName(settings.params.high_note) }} · dots = the keys sampled
                </span>
              </h3>
              <KeyRangePiano
                v-model:low="settings.params.low_note"
                v-model:high="settings.params.high_note"
                :sampled="settings.plan?.pitches ?? []"
              />
            </div>
            <div class="panel">
              <h3>Sample Slots <span class="text-fg-dim normal-case tracking-normal" v-if="slice.summary">· click to audition</span></h3>
              <SlotGrid :plan="plan" :results="store.step === 'slice' ? slice.results : new Map()" @pick="slice.play" />
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
