<script setup lang="ts">
import { Feather, Gauge, LoaderCircle, Music, Pencil, Redo2, Repeat, Save, Undo2 } from "lucide-vue-next";
import { ask } from "@tauri-apps/plugin-dialog";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useEditStore } from "../stores/edit";
import { shortName, useMidiStore } from "../stores/midi";
import DropZone from "../components/DropZone.vue";
import VelocityBar from "../components/VelocityBar.vue";
import SampleEditor from "../components/SampleEditor.vue";
import LiveKeyboard from "../components/LiveKeyboard.vue";
import AmpEnvelope from "../components/AmpEnvelope.vue";
import SaveElmultiDialog from "../components/SaveElmultiDialog.vue";
import NormalizeDialog from "../components/NormalizeDialog.vue";
import ThinDialog from "../components/ThinDialog.vue";
import LoopSearchOptions from "../components/LoopSearchOptions.vue";
import InfoHint from "../components/InfoHint.vue";
import KeyMap from "../components/KeyMap.vue";
import { noteName } from "../format";
import type { KeyZone, SampleSlot } from "../types";

const store = useEditStore();
/** The Save dialog: a new .elmulti, or the one opened overwritten. */
const saving = ref(false);
/** The Normalize and "Save a lighter copy" dialogs (they write files, then Edit opens the result). */
const normalizing = ref(false);
const thinning = ref(false);
const dialogOpen = computed(() => saving.value || normalizing.value || thinning.value);
/** From a dialog that needs the changes saved first: its own Save dialog instead. */
function saveFirst() {
  normalizing.value = false;
  thinning.value = false;
  saving.value = true;
}
const midi = useMidiStore();
/** Arrows move through the sample slots (← → key zones, ↑ ↓ velocity layers), each slot's loop point
 *  playing as it is reached; Space plays / stops the shown slot's loop point, Esc stops. Keys typed into a
 *  field are left alone; the letter keys stay the keyboard's. */
function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null;
  if (t && ["INPUT", "SELECT", "TEXTAREA"].includes(t.tagName)) return;
  if ((e.ctrlKey || e.metaKey) && !e.altKey && store.multi && !dialogOpen.value) {
    const k = e.key.toLowerCase();
    if (k === "z" && !e.shiftKey) return void (e.preventDefault(), store.undo());
    if ((k === "z" && e.shiftKey) || k === "y") return void (e.preventDefault(), store.redo());
  }
  if (e.ctrlKey || e.metaKey || e.altKey || !store.multi || !store.zone || dialogOpen.value) return;
  if (e.key === "Tab" && !e.shiftKey) {
    e.preventDefault();
    store.comparing = !store.comparing;
    return;
  }
  const loops = (s: SampleSlot | null) => !!s && s["loop-mode"] === "Forward";
  if (e.key === "Escape") return void (store.loopPoint && store.stopLoopPoint());
  if (e.code === "Space") {
    e.preventDefault();
    if (store.loopPoint) store.stopLoopPoint();
    else if (loops(store.slot)) void store.hearLoopPoint(store.slot!);
    return;
  }
  const dz = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
  const dl = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0;
  if (!dz && !dl) return;
  e.preventDefault();
  const zi = Math.max(0, Math.min(store.zones.length - 1, store.zoneIdx + dz));
  const layers = store.zones[zi]["velocity-layers"].length;
  const li = Math.max(0, Math.min(layers - 1, store.layerIdx + dl));
  if (zi === store.zoneIdx && li === store.layerIdx) return;
  store.select(zi, li);
  if (loops(store.slot)) void store.hearLoopPoint(store.slot!);
  else if (store.loopPoint) store.stopLoopPoint();
}
onMounted(() => {
  store.activate();
  window.addEventListener("keydown", onKey);
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  store.deactivate();
});

/** Find Loop on every slot; slots that already loop are replaced only once the user says so. */
async function findAll() {
  let replace = false;
  if (store.loopedCount) {
    replace = await ask(`${store.loopedCount} sample slot(s) already have a loop. Look for a new loop in those too?`, {
      title: "Find loops",
      okLabel: "Replace their loops",
      cancelLabel: "Keep their loops",
    });
  }
  await store.findAllLoops(replace);
}

/** How the shown layer's sample slots take turns (`strategy`). */
function setStrategy(v: string) {
  if (!store.layer) return;
  store.layer.strategy = v;
  store.touch();
}

/** The level row under the grid (RMS of the sounding part, loudest layer): bars scaled from 6 dB under the
 *  softest key zone to the loudest, so differences of a few dB show. */
const levelRange = computed(() => {
  const dbs = store.zones.map((z) => store.levelOf(z)?.rms_db).filter((d): d is number => d !== undefined);
  return dbs.length ? { lo: Math.min(...dbs) - 6, hi: Math.max(...dbs) } : { lo: -48, hi: 0 };
});
function levelHeight(z: KeyZone): number {
  const l = store.levelOf(z);
  const { lo, hi } = levelRange.value;
  return l ? Math.max(4, Math.min(100, ((l.rms_db - lo) / Math.max(1, hi - lo)) * 100)) : 0;
}
function levelLabel(z: KeyZone): string {
  const o = store.levelOff(z);
  if (o === null || Math.abs(o) < 3) return "";
  return `${o > 0 ? "+" : ""}${Math.round(o)}`;
}
function levelTitle(z: KeyZone): string {
  const l = store.levelOf(z);
  if (!l) return "Silent or not measured";
  const o = store.levelOff(z);
  return `${l.rms_db.toFixed(1)} dB (peak ${l.peak_db.toFixed(1)} dB)` + (o === null ? "" : `, ${o >= 0 ? "+" : ""}${o.toFixed(1)} dB against the key zones around it`);
}

/** The tuning row under the grid: cents from the key center as it is now ("?" when uncertain, "–" no pitch). */
function tuneLabel(z: KeyZone): string {
  if (!store.hasTuning(z)) return "";
  const t = store.tuningOf(z);
  const c = store.centsOf(z);
  if (!t || c === null) return "–";
  const r = Math.round(c);
  return `${r > 0 ? "+" : ""}${r}${store.tuningSure(t) ? "" : "?"}`;
}
function tuneClass(z: KeyZone): string {
  const t = store.tuningOf(z);
  const c = store.centsOf(z);
  if (!t || c === null || !store.tuningSure(t)) return "text-fg-dim";
  return Math.abs(c) >= 5 ? "text-warn" : "text-fg-dim";
}
function tuneTitle(z: KeyZone): string {
  const t = store.tuningOf(z);
  if (!t) return "No clear pitch found";
  return `Sounds at ${t.pitch.toFixed(2)} (key center ${z["key-center"]}), ${Math.round(t.clarity * 100)} % of the measures agree`;
}

/** The slot grid: key zones across, velocity layers up (loudest on top). */
const maxLayers = computed(() => Math.max(0, ...store.zones.map((z) => z["velocity-layers"].length)));
const rows = computed(() => Array.from({ length: maxLayers.value }, (_, i) => maxLayers.value - 1 - i));
type Status = "good" | "fair" | "poor" | "none" | "looped" | "off";
/** Slots whose sample is still being decoded when the file opens: they pulse in the grid until it is in. */
const pending = computed(() => new Set(store.arming?.pending ?? []));
const loadingAt = (zi: number, li: number) => {
  const s = slotAt(zi, li);
  return !!s && pending.value.has(s.sample);
};
function statusOf(slot: SampleSlot | undefined): Status {
  if (!slot) return "off";
  if (store.hasResult(slot)) {
    const r = store.resultOf(slot);
    if (!r) return "none";
    if (slot["loop-mode"] === "Forward") return r.quality;
  }
  return slot["loop-mode"] === "Forward" ? "looped" : "off";
}
const STATUS: Record<Status, { cls: string; text: string }> = {
  looped: { cls: "bg-accent/60", text: "loops" },
  good: { cls: "bg-accent", text: "good loop found" },
  fair: { cls: "bg-warn", text: "fair loop found" },
  poor: { cls: "bg-bad", text: "poor loop found" },
  none: { cls: "bg-line", text: "no held part" },
  off: { cls: "bg-bg-3", text: "no loop" },
};
const LEGEND: Status[] = ["off", "looped", "good", "fair", "poor", "none"];
const slotAt = (zi: number, li: number) => store.zones[zi]?.["velocity-layers"][li]?.["sample-slots"][0];
/** Thresholds (0..127) of layer `li` across the key zones that have it. */
function thresholds(li: number): number[] {
  return [...new Set(store.zones.filter((z) => z["velocity-layers"][li]).map((z) => Math.round(z["velocity-layers"][li].velocity * 127)))];
}
/** A row's label: the layer's threshold, "*" when the key zones differ (the shown zone's then, else the lowest). */
function rowLabel(li: number): string {
  const t = thresholds(li);
  const own = store.zone?.["velocity-layers"][li];
  const v = own ? Math.round(own.velocity * 127) : Math.min(...t);
  return `≥${v}${t.length > 1 ? "*" : ""}`;
}
function rowTitle(li: number): string {
  const t = thresholds(li);
  return t.length > 1
    ? `Velocity layer ${li + 1}: its threshold differs between key zones (${t.sort((a, b) => a - b).map((v) => `≥${v}`).join(", ")}); each cell shows its own`
    : `Velocity layer ${li + 1}: played from velocity ${t[0]}`;
}
const isManual = (zi: number, li: number) => {
  const s = slotAt(zi, li);
  return !!s && store.isManual(s);
};
function cellTitle(zi: number, li: number) {
  const z = store.zones[zi];
  const l = z["velocity-layers"][li];
  const s = l["sample-slots"][0];
  const hand = s && store.isManual(s) ? " · edited by hand" : "";
  const state = loadingAt(zi, li) ? "loading" : STATUS[statusOf(s)].text;
  return `${noteName(z.pitch)} · velocity ≥ ${Math.round(l.velocity * 127)}\n${s?.sample ?? "empty"} · ${state}${hand}`;
}
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <!-- What can be done to the whole multi-sample, always in sight once a file is open. -->
    <div class="panel flex flex-col gap-3 mb-5" v-if="store.multi">
      <div class="flex items-center gap-3 flex-wrap">
        <div class="text-lg font-semibold min-w-0 truncate">{{ store.multi.name || "Untitled" }}</div>
        <div class="text-fg-dim tabular-nums">{{ store.zones.length }} key zones · {{ maxLayers }} velocity layer(s) · {{ store.loopedCount }} looping</div>
        <div class="flex-1"></div>
        <span class="text-fg-dim text-[12px] [overflow-wrap:anywhere]" v-if="store.saved">saved to {{ store.saved.split(/[\\/]/).pop() }}</span>
        <span class="text-warn text-[12px]" v-else-if="store.dirty">changes not saved yet</span>
        <button class="px-2" :disabled="!store.canUndo" @click="store.undo" aria-label="Undo (Ctrl+Z)"><Undo2 class="icon" /></button>
        <button class="px-2" :disabled="!store.canRedo" @click="store.redo" aria-label="Redo (Ctrl+Shift+Z)"><Redo2 class="icon" /></button>
        <button class="primary" :disabled="!store.dirty" @click="saving = true"><Save class="icon" />Save as…</button>
      </div>
      <div class="flex items-center gap-2 flex-wrap">
        <span class="inline-flex items-center gap-1">
          <button :disabled="!!store.findingLoops" @click="findAll"><Repeat class="icon" />Find loops</button>
          <InfoHint text="Looks for a loop in the held part of every sample slot. Its settings and the results are in the Multi-sample panel below." />
        </span>
        <span class="inline-flex items-center gap-1">
          <button :disabled="!!store.checkingTuning" @click="store.checkTuning"><Music class="icon" />Check tuning and levels</button>
          <InfoHint text="Measures the pitch and the level of each key zone. Nothing changes until you choose to set the key centers." />
        </span>
        <span class="inline-flex items-center gap-1">
          <button @click="normalizing = true"><Gauge class="icon" />Normalize…</button>
          <InfoHint text="Brings the loudest sample of each velocity layer (or of the whole multi-sample) to the level you choose. Notes keep their levels next to each other." />
        </span>
        <span class="inline-flex items-center gap-1">
          <button @click="thinning = true"><Feather class="icon" />Lighter copy…</button>
          <InfoHint text="Saves a copy with fewer key zones and velocity layers, without rendering again." align="end" />
        </span>
      </div>
    </div>
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>File</h3>
          <DropZone label=".elmulti" :extensions="['elmulti']" @file="store.load" />
          <div class="text-fg-dim flex items-center gap-2" v-if="store.opening"><LoaderCircle class="icon animate-spin" />Opening the file…</div>
          <div class="tabular-nums text-fg-dim break-all" v-if="store.path">{{ store.path }}</div>
          <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.multi">
          <h3>Multi-sample</h3>
          <div class="field">
            <label>Name</label>
            <input type="text" class="w-[170px]" v-model="store.multi.name" @input="store.touch" />
          </div>
          <div class="text-fg-dim">{{ store.loopedCount }} sample slot(s) looping</div>
          <LoopSearchOptions />
          <template v-if="store.findingLoops">
            <div class="progress"><div class="bar" :style="{ width: (store.findingLoops.total ? (store.findingLoops.done / store.findingLoops.total) * 100 : 100) + '%' }"></div></div>
            <div class="text-fg-dim tabular-nums">Looking for loops: {{ store.findingLoops.done }} / {{ store.findingLoops.total }}</div>
          </template>
          <div class="text-fg-dim text-[13px]" v-else-if="store.loopSummary.total">
            <span class="text-accent">{{ store.loopSummary.good }} good</span> · <span class="text-warn">{{ store.loopSummary.fair }} fair</span> · <span class="text-bad">{{ store.loopSummary.poor }} poor</span> · {{ store.loopSummary.none }} without a held part.
            Listen to the fair and poor ones, then Save.
          </div>
          <div class="msg msg-err" v-if="store.loopError">{{ store.loopError }}</div>
          <template v-if="store.checkingTuning">
            <div class="progress"><div class="bar" :style="{ width: (store.checkingTuning.done / Math.max(1, store.checkingTuning.total)) * 100 + '%' }"></div></div>
            <div class="text-fg-dim tabular-nums">Measuring: {{ store.checkingTuning.done }} / {{ store.checkingTuning.total }}</div>
          </template>
          <template v-else-if="store.tuning.size">
            <div class="text-[13px]" v-if="store.detuned.length">
              {{ store.detuned.length }} key zone(s) off by 5 cents or more (cents under the grid).
              <button class="mt-1.5 justify-start" @click="store.retuneAll"><Music class="icon" />Set their key centers to the pitch measured</button>
            </div>
            <div class="text-fg-dim text-[13px]" v-else>Every key zone measured is within 5 cents of its key center.</div>
            <div class="text-[13px]" v-if="store.levelOutliers.length">
              {{ store.levelOutliers.length }} key zone(s) 3 dB or more louder or softer than the ones around them (level
              under the grid): {{ store.levelOutliers.map((z) => noteName(z.pitch)).join(", ") }}.
            </div>
            <div class="text-fg-dim text-[13px]" v-else-if="store.levels.size">No key zone stands out in level.</div>
            <div class="text-fg-dim text-[12px]">
              Nothing changes until you click: a sound detuned on purpose stays as it is. Key centers with decimals are part
              of the format, not yet checked on the Tonverk.
            </div>
          </template>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.multi">
          <h3>Play</h3>
          <div class="text-fg-dim flex items-center gap-2 text-[12px]" v-if="!store.armed && !store.armError"><LoaderCircle class="icon animate-spin" />Loading the samples, the keys work once they are in…</div>
          <div class="flex items-center gap-2 text-[13px]">
            <span class="text-fg-dim">Plays</span>
            <div class="inline-flex rounded border border-line overflow-hidden">
              <button class="px-2.5 py-0.5 rounded-none border-0" :class="{ primary: !store.comparing }" @click="store.comparing = false">Edited</button>
              <button class="px-2.5 py-0.5 rounded-none border-0" :class="{ primary: store.comparing }" @click="store.comparing = true">Original</button>
            </div>
            <kbd class="px-1 rounded border border-line text-fg text-[11px] font-sans">Tab</kbd>
            <InfoHint text="The original is the file as it was when you opened it. Switch while you play to hear what your loops, key centers and thresholds changed on the same notes. Tab switches too." />
          </div>
          <LiveKeyboard :enabled="!!store.armed" :velocity="store.keyVelocity" :pitches="store.armed?.pitches ?? []" :focus="store.zone?.pitch ?? null" />
          <label class="flex items-center gap-2 cursor-pointer" title="Each note shows the sample slot it plays">
            <input type="checkbox" v-model="store.follow" /> Follow the keyboard: each note shows its sample slot
          </label>
          <div class="text-fg-dim text-[12px]">
            The multi-sample as it is on screen, loops and thresholds included, saved or not. The velocity follows the
            layer shown; the outlined key is its key zone<template v-if="midi.current">. {{ shortName(midi.current) }} plays it too</template>.
          </div>
          <div class="msg msg-err" v-if="store.armError">{{ store.armError }}</div>
          <div class="msg msg-warn" v-if="store.armed?.missing.length">
            {{ store.armed.missing.length }} sample file(s) not found, their notes are silent.
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.multi">
          <h3>Amp Envelope</h3>
          <AmpEnvelope v-model="store.envelope" />
          <div class="text-fg-dim text-[12px]">
            For listening only: the keyboard and Hear the loop play through it. A multi-sample holds no envelope, the
            Tonverk's AMP page does, and its times may not match these exactly.
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1" v-if="store.multi && store.zone">
        <div class="panel flex flex-col gap-2 border-accent" v-if="store.arming">
          <div class="flex items-center gap-2 font-semibold">
            <LoaderCircle class="icon animate-spin text-accent" />Loading the samples
            <span class="ml-auto tabular-nums text-fg-dim font-normal">{{ store.arming.done }} / {{ store.arming.total }}</span>
          </div>
          <div class="progress"><div class="bar" :style="{ width: (store.arming.done / store.arming.total) * 100 + '%' }"></div></div>
          <div class="text-fg-dim text-[12px]">The slots still loading pulse in the grid. The keyboard and the waveforms wait for them; only the first opening of a multi-sample takes this long.</div>
        </div>
        <div class="panel flex flex-col gap-2">
          <h3>Sample Slots</h3>
          <div class="overflow-auto">
            <table class="border-separate border-spacing-0.5">
              <tbody>
                <tr v-for="li in rows" :key="li">
                  <th
                    class="font-medium text-[11px] pr-1.5 text-right whitespace-nowrap tabular-nums"
                    :class="li === store.layerIdx ? 'text-fg font-semibold' : 'text-fg-dim'"
                    :title="rowTitle(li)"
                  >{{ li + 1 }} <span class="opacity-70">{{ rowLabel(li) }}</span></th>
                  <td
                    v-for="(z, zi) in store.zones"
                    :key="z.pitch"
                    class="w-[22px] min-w-[22px] h-[18px] rounded-[3px] relative p-0"
                    :class="[
                      z['velocity-layers'][li] ? ['cursor-pointer hover:outline hover:outline-1 hover:outline-fg', loadingAt(zi, li) ? 'border border-dashed border-fg-dim animate-pulse' : STATUS[statusOf(slotAt(zi, li))].cls] : '',
                      zi === store.zoneIdx && li === store.layerIdx ? 'outline-[3px] outline-accent outline-offset-1 z-10' : '',
                      (zi === store.zoneIdx || li === store.layerIdx) && z['velocity-layers'][li] ? '' : 'opacity-80',
                    ]"
                    :title="z['velocity-layers'][li] ? cellTitle(zi, li) : ''"
                    @click="z['velocity-layers'][li] && store.select(zi, li)"
                  >
                    <!-- Sounding: lit while the note plays, fading over the release -->
                    <div
                      v-if="store.sounding.has(`${zi}-${li}`)"
                      class="absolute inset-0 rounded-[3px] border-2 border-fg flex items-center justify-center pointer-events-none"
                      :style="{ opacity: 0.3 + 0.7 * (store.sounding.get(`${zi}-${li}`) ?? 0) }"
                    ><span v-if="!isManual(zi, li)" class="w-1.5 h-1.5 rounded-full bg-fg"></span></div>
                    <div v-if="isManual(zi, li)" class="relative w-full h-full flex items-center justify-center">
                      <Pencil class="w-2.5 h-2.5 text-fg" :stroke-width="3" />
                    </div>
                  </td>
                </tr>
                <tr>
                  <th></th>
                  <th
                    v-for="(z, zi) in store.zones"
                    :key="z.pitch"
                    class="text-[11px] px-0.5 text-center"
                    :class="zi === store.zoneIdx ? 'text-fg font-semibold' : 'text-fg-dim font-medium'"
                  >{{ noteName(z.pitch) }}</th>
                </tr>
                <tr v-if="store.levels.size">
                  <th class="text-[10px] text-fg-dim font-normal pr-1.5 text-right align-bottom">level</th>
                  <td v-for="z in store.zones" :key="z.pitch" class="align-bottom px-0.5" :title="levelTitle(z)">
                    <div class="h-6 flex items-end justify-center">
                      <div
                        class="w-full max-w-4 rounded-t-[2px]"
                        :class="Math.abs(store.levelOff(z) ?? 0) >= 3 ? 'bg-warn' : 'bg-fg-dim/60'"
                        :style="{ height: levelHeight(z) + '%' }"
                      ></div>
                    </div>
                    <div class="text-[10px] text-center tabular-nums text-warn h-3.5 leading-3.5">{{ levelLabel(z) }}</div>
                  </td>
                </tr>
                <tr v-if="store.tuning.size">
                  <th class="text-[10px] text-fg-dim font-normal pr-1.5 text-right">cents</th>
                  <td v-for="z in store.zones" :key="z.pitch" class="text-[10px] text-center tabular-nums" :class="tuneClass(z)" :title="tuneTitle(z)">{{ tuneLabel(z) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <div class="flex gap-3 flex-wrap text-[12px] text-fg-dim">
            <span v-if="store.arming" class="inline-flex items-center gap-1"><span class="w-3 h-3 rounded-[3px] border border-dashed border-fg-dim animate-pulse"></span>loading</span>
            <span v-for="s in LEGEND" :key="s" class="inline-flex items-center gap-1"><span class="w-3 h-3 rounded-[3px]" :class="STATUS[s].cls"></span>{{ STATUS[s].text }}</span>
            <span class="inline-flex items-center gap-1"><Pencil class="w-3 h-3 text-fg" :stroke-width="3" />edited by hand ({{ store.manual.size }})</span>
            <span class="inline-flex items-center gap-1"><span class="w-3 h-3 rounded-[3px] outline-2 outline-accent"></span>shown</span>
            <span class="inline-flex items-center gap-1"><span class="w-3 h-3 rounded-[3px] border-2 border-fg flex items-center justify-center"><span class="w-1 h-1 rounded-full bg-fg"></span></span>playing</span>
            <span>· key zones across, velocity layers up (number and threshold on the left)</span>
          </div>
          <div class="text-fg-dim text-[12px]">
            <kbd class="px-1 rounded border border-line text-fg font-sans">←</kbd> <kbd class="px-1 rounded border border-line text-fg font-sans">→</kbd> key zones, <kbd class="px-1 rounded border border-line text-fg font-sans">↑</kbd> <kbd class="px-1 rounded border border-line text-fg font-sans">↓</kbd> velocity layers: each slot's loop point plays as you reach it.
            <kbd class="px-1 rounded border border-line text-fg font-sans">Space</kbd> plays or stops it, <kbd class="px-1 rounded border border-line text-fg font-sans">Esc</kbd> stops.
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.slot">
          <h3>
            {{ noteName(store.zone.pitch) }} · velocity ≥ {{ Math.round((store.layer?.velocity ?? 0) * 127) }}
            <span class="text-fg-dim normal-case tracking-normal">(layer {{ store.layerIdx + 1 }} of {{ store.layerCount }})</span>
          </h3>
          <div class="flex gap-1 flex-wrap" v-if="(store.layer?.['sample-slots'].length ?? 0) > 1">
            <button
              v-for="(_, si) in store.layer?.['sample-slots']"
              :key="si"
              class="px-2 py-0.5 text-[12px]"
              :class="{ primary: si === store.slotIdx }"
              @click="store.slotIdx = si"
            >Slot {{ si + 1 }}</button>
            <label class="ml-auto flex items-center gap-1.5 text-[12px] text-fg-dim">
              Played
              <select class="py-0.5 text-[12px]" :value="store.layer!.strategy" @change="setStrategy(($event.target as HTMLSelectElement).value)">
                <option value="Forward">in turn (Forward)</option>
                <option value="Random">at random (Random)</option>
                <option v-if="!['Forward', 'Random'].includes(store.layer!.strategy)" :value="store.layer!.strategy">{{ store.layer!.strategy }}</option>
              </select>
              <InfoHint
                align="end"
                text="Several sample slots in a velocity layer are takes of the same note the Tonverk alternates between (round robin). Forward plays them in turn, as every factory multi-sample does. Random is reported to work by Tonverk users, not documented by Elektron: check it on the device. Tontools' keyboard always plays the first slot."
              />
            </label>
          </div>
          <SampleEditor :key="`${store.zoneIdx}-${store.layerIdx}-${store.slotIdx}`" :slot="store.slot" />
        </div>

        <div class="panel">
          <h3>Velocity Layers · {{ noteName(store.zone.pitch) }} <span class="text-fg-dim normal-case tracking-normal">(pitch {{ store.zone.pitch }}, key center {{ store.zone["key-center"] }})</span></h3>
          <div class="flex items-center gap-2.5 flex-wrap text-[13px] mb-2" v-if="store.hasTuning(store.zone)">
            <template v-if="store.tuningOf(store.zone)">
              <span>
                Sounds at {{ store.tuningOf(store.zone)!.pitch.toFixed(2) }}:
                <span :class="tuneClass(store.zone)">{{ tuneLabel(store.zone) }} cents</span> from its key center<template v-if="!store.tuningSure(store.tuningOf(store.zone)!)">, an uncertain measure (a chord, a chorus, a sound that glides)</template>.
              </span>
              <button class="px-2 py-0.5 text-[12px]" :disabled="Math.abs(store.centsOf(store.zone) ?? 0) < 0.5" @click="store.retune(store.zone)">
                Set the key center to {{ (Math.round(store.tuningOf(store.zone)!.pitch * 100) / 100).toFixed(2) }}
              </button>
            </template>
            <span v-else class="text-fg-dim">No clear pitch found in this key zone (a chord, noise, a sound that fades fast).</span>
          </div>
          <div class="text-[13px] mb-2" v-if="store.levelOf(store.zone)">
            Plays at {{ store.levelOf(store.zone)!.rms_db.toFixed(1) }} dB (peak {{ store.levelOf(store.zone)!.peak_db.toFixed(1) }} dB)<template
              v-if="store.levelOff(store.zone) !== null"
              >,
              <span :class="Math.abs(store.levelOff(store.zone)!) >= 3 ? 'text-warn' : ''">{{ Math.abs(store.levelOff(store.zone)!).toFixed(1) }} dB
                {{ store.levelOff(store.zone)! >= 0 ? "louder" : "softer" }}</span>
              than the key zones around it</template>.
          </div>
          <VelocityBar :layers="store.zone['velocity-layers']" @move="store.setThreshold" />
          <label class="text-fg-dim flex items-center gap-2 cursor-pointer"><input type="checkbox" v-model="store.applyToAllZones" /> Apply to every key zone with the same layer count ({{ store.layerCount }})</label>
        </div>

        <div class="panel">
          <h3 class="flex items-center gap-2">
            Key Map
            <InfoHint
              text="Which key zone each key plays, and how far its sample is pitched up (bar up) or down (bar down) to get there. Assumed as Preview and the keyboard play it: the nearest key zone, a tie to the lower one. Elektron does not document the Tonverk's rule. Click a key to show its key zone."
            />
          </h3>
          <KeyMap :zones="store.zones" :selected="store.zoneIdx" @select="(zi) => store.select(zi, Math.min(store.layerIdx, store.zones[zi]['velocity-layers'].length - 1))" />
        </div>
      </div>
      <div class="panel text-fg-dim flex-1" v-else>Open a .elmulti file to edit it.</div>
    </div>
    <SaveElmultiDialog v-if="saving" @close="saving = false" />
    <NormalizeDialog v-if="normalizing" @close="normalizing = false" @save="saveFirst" />
    <ThinDialog v-if="thinning" @close="thinning = false" @save="saveFirst" />
  </div>
</template>
