<script setup lang="ts">
import { FileMusic, Save, Trash2 } from "lucide-vue-next";
import { onMounted } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { useGenerateStore } from "../stores/generate";
import { formatDuration } from "../format";

const store = useGenerateStore();
onMounted(store.init);

async function pickDirAndGenerate() {
  const dir = await open({ directory: true, title: "Output folder for the MIDI file and the plan" });
  if (typeof dir === "string") await store.generate(dir);
}
</script>

<template>
  <div class="screen" v-if="store.params">
    <div class="row">
      <div class="col" style="width: 360px">
        <div class="panel col">
          <h3>Presets</h3>
          <div class="field">
            <label>Preset</label>
            <select :value="store.selectedPreset" @change="store.applyPreset(($event.target as HTMLSelectElement).value)" style="width: 220px">
              <option value="" disabled>Custom</option>
              <optgroup label="Built-in">
                <option v-for="p in store.presets.filter((p) => p.builtin)" :key="p.name" :value="p.name">{{ p.name }}</option>
              </optgroup>
              <optgroup label="Mine" v-if="store.presets.some((p) => !p.builtin)">
                <option v-for="p in store.presets.filter((p) => !p.builtin)" :key="p.name" :value="p.name">{{ p.name }}</option>
              </optgroup>
            </select>
          </div>
          <div class="field">
            <label>Save as</label>
            <span>
              <input type="text" v-model="store.presetName" placeholder="Preset name" style="width: 150px" @keydown.enter="store.savePreset()" />
              <button :disabled="!store.presetName.trim()" @click="store.savePreset()" style="margin-left: 6px"><Save class="icon" />Save</button>
            </span>
          </div>
          <div class="actions" style="margin-top: 0" v-if="store.selectedPreset && !store.selectedIsBuiltin">
            <button @click="store.deletePreset(store.selectedPreset)"><Trash2 class="icon" />Delete “{{ store.selectedPreset }}”</button>
          </div>
          <div class="msg err" v-if="store.presetError">{{ store.presetError }}</div>
        </div>

        <div class="panel col">
          <h3>Key Range</h3>
          <div class="field">
            <label>Low Key (MIDI)</label>
            <input type="number" min="0" max="127" v-model.number="store.params.low_note" />
          </div>
          <div class="field">
            <label>High Key (MIDI)</label>
            <input type="number" min="0" max="127" v-model.number="store.params.high_note" />
          </div>
          <div class="field">
            <label>Step (semitones)</label>
            <input type="number" min="1" max="24" v-model.number="store.params.step" />
          </div>
        </div>

        <div class="panel col">
          <h3>Velocity Layers</h3>
          <div class="field">
            <label>Layers</label>
            <input type="number" min="1" max="32" v-model.number="store.params.layers" />
          </div>
          <div class="field">
            <label>Curve</label>
            <select v-model="store.params.curve">
              <option value="linear">Linear</option>
              <option value="tight_high">Tight at the top</option>
            </select>
          </div>
          <div class="field">
            <label>Velocity Min / Max</label>
            <span>
              <input type="number" min="1" max="127" v-model.number="store.params.vel_min" />
              <input type="number" min="1" max="127" v-model.number="store.params.vel_max" style="margin-left: 6px" />
            </span>
          </div>
          <div class="dim mono" v-if="store.plan">{{ store.plan.velocities.join(" · ") }}</div>
        </div>

        <div class="panel col">
          <h3>Timing</h3>
          <div class="field">
            <label>Note Length</label>
            <span><input type="number" min="0.1" step="0.5" v-model.number="store.params.note_len" /><span class="unit">s</span></span>
          </div>
          <div class="field">
            <label>Release</label>
            <span><input type="number" min="0" step="0.1" v-model.number="store.params.release" /><span class="unit">s</span></span>
          </div>
          <div class="field">
            <label>Guard</label>
            <span><input type="number" min="0" step="0.1" v-model.number="store.params.guard" /><span class="unit">s</span></span>
          </div>
          <div class="field">
            <label>Pre-roll</label>
            <span><input type="number" min="0" step="0.1" v-model.number="store.params.pre_roll" /><span class="unit">s</span></span>
          </div>
          <div class="field">
            <label>BPM</label>
            <span><input type="number" min="20" max="300" v-model.number="store.params.bpm" /><span class="unit"></span></span>
          </div>
        </div>
      </div>

      <div class="col" style="flex: 1">
        <div class="stats" v-if="store.plan">
          <div class="stat">
            <div class="value mono">{{ store.plan.sample_count }}</div>
            <div class="label">samples</div>
          </div>
          <div class="stat">
            <div class="value mono">{{ formatDuration(store.plan.total_secs) }}</div>
            <div class="label">render length ({{ (store.plan.total_secs / 60).toFixed(1) }} min)</div>
          </div>
          <div class="stat">
            <div class="value mono">{{ store.plan.size_gb.toFixed(2) }} GB</div>
            <div class="label">stereo 48 kHz 24-bit</div>
          </div>
        </div>
        <div class="msg err" v-if="store.error">{{ store.error }}</div>

        <div class="panel col">
          <h3>Output</h3>
          <div class="field">
            <label>Base file name</label>
            <input type="text" v-model="store.baseName" style="width: 220px" />
          </div>
          <div class="dim">
            Writes <span class="mono">{{ store.baseName }}.mid</span> and <span class="mono">{{ store.baseName }}_plan.json</span>.
            Import the MIDI into Live at {{ store.params.bpm }} BPM and put the VST on the track. Live sizes the clip to the last note-off, so set the export selection from 1.1.1 to at least {{ formatDuration(store.plan?.total_secs ?? 0) }} (the loop brace or the clip end), then export at 48 kHz / 24-bit.
          </div>
          <div class="actions">
            <button class="primary" :disabled="!store.plan || store.busy" @click="pickDirAndGenerate"><FileMusic class="icon" />Generate MIDI and plan…</button>
          </div>
          <div class="msg ok" v-if="store.lastOutput">
            <div>{{ store.lastOutput.midi }}</div>
            <div>{{ store.lastOutput.plan }}</div>
          </div>
        </div>

        <div class="panel" v-if="store.plan">
          <h3>Slot Order</h3>
          <div class="dim">
            {{ store.plan.pitches.length }} keys × {{ store.plan.velocities.length }} velocity layers, ascending key then ascending velocity.
            One MIDI marker per key. First slot at {{ store.plan.slots[0]?.start }} s, then one slot every {{ (store.params.note_len + store.params.release + store.params.guard).toFixed(2) }} s.
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
