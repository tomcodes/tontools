<script setup lang="ts">
import { Save } from "lucide-vue-next";
import { useEditStore } from "../stores/edit";
import DropZone from "../components/DropZone.vue";
import VelocityBar from "../components/VelocityBar.vue";
import SampleEditor from "../components/SampleEditor.vue";
import { noteName } from "../format";

const store = useEditStore();
</script>

<template>
  <div class="screen">
    <div class="row">
      <div class="col" style="width: 300px">
        <div class="panel col">
          <h3>File</h3>
          <DropZone label=".elmulti" :extensions="['elmulti']" @file="store.load" />
          <div class="mono dim" v-if="store.path">{{ store.path }}</div>
          <div class="msg err" v-if="store.error">{{ store.error }}</div>
        </div>

        <div class="panel col" v-if="store.multi">
          <h3>Multi-sample</h3>
          <div class="field">
            <label>Name</label>
            <input type="text" v-model="store.multi.name" @input="store.touch" style="width: 170px" />
          </div>
          <div class="dim">{{ store.zones.length }} key zones</div>
          <div class="actions">
            <button class="primary" :disabled="!store.dirty" @click="store.save"><Save class="icon" />Save</button>
            <span class="dim" v-if="store.saved">saved</span>
          </div>
        </div>

        <div class="panel col" v-if="store.multi">
          <h3>Key Zones</h3>
          <div class="zones">
            <button
              v-for="(z, i) in store.zones"
              :key="z.pitch"
              :class="{ active: i === store.zoneIdx }"
              @click="store.zoneIdx = i"
            >{{ noteName(z.pitch) }}</button>
          </div>
        </div>
      </div>

      <div class="col" style="flex: 1" v-if="store.zone">
        <div class="panel">
          <h3>Velocity Layers · {{ noteName(store.zone.pitch) }} <span class="dim">(pitch {{ store.zone.pitch }}, key center {{ store.zone["key-center"] }})</span></h3>
          <VelocityBar :layers="store.zone['velocity-layers']" @move="store.setThreshold" />
          <label class="dim"><input type="checkbox" v-model="store.applyToAllZones" /> Apply to every key zone with the same layer count ({{ store.layerCount }})</label>
        </div>

        <div class="panel">
          <h3>Sample Slots</h3>
          <template v-for="(layer, li) in store.zone['velocity-layers']" :key="li">
            <SampleEditor
              v-for="(slot, si) in layer['sample-slots']"
              :key="si"
              :slot="slot"
              :velocity127="Math.round(layer.velocity * 127)"
            />
          </template>
        </div>
      </div>
      <div class="panel dim" style="flex: 1" v-else>Open a .elmulti file to edit it.</div>
    </div>
  </div>
</template>

<style scoped>
.zones { display: flex; flex-wrap: wrap; gap: 4px; }
.zones button { padding: 3px 7px; font-size: 11px; }
.zones button.active { background: var(--accent); color: #0f1512; border-color: var(--accent); }
</style>
