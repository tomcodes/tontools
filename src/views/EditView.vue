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
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-75 shrink-0">
        <div class="panel flex flex-col gap-2.5">
          <h3>File</h3>
          <DropZone label=".elmulti" :extensions="['elmulti']" @file="store.load" />
          <div class="tabular-nums text-fg-dim break-all" v-if="store.path">{{ store.path }}</div>
          <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.multi">
          <h3>Multi-sample</h3>
          <div class="field">
            <label>Name</label>
            <input type="text" class="w-[170px]" v-model="store.multi.name" @input="store.touch" />
          </div>
          <div class="text-fg-dim">{{ store.zones.length }} key zones</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="!store.dirty" @click="store.save"><Save class="icon" />Save</button>
            <span class="text-fg-dim" v-if="store.saved">saved</span>
          </div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.multi">
          <h3>Key Zones</h3>
          <div class="flex flex-wrap gap-1">
            <button
              v-for="(z, i) in store.zones"
              :key="z.pitch"
              class="px-[7px] py-[3px] text-[11px]"
              :class="{ primary: i === store.zoneIdx }"
              @click="store.zoneIdx = i"
            >{{ noteName(z.pitch) }}</button>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1" v-if="store.zone">
        <div class="panel">
          <h3>Velocity Layers · {{ noteName(store.zone.pitch) }} <span class="text-fg-dim normal-case tracking-normal">(pitch {{ store.zone.pitch }}, key center {{ store.zone["key-center"] }})</span></h3>
          <VelocityBar :layers="store.zone['velocity-layers']" @move="store.setThreshold" />
          <label class="text-fg-dim flex items-center gap-2 cursor-pointer"><input type="checkbox" v-model="store.applyToAllZones" /> Apply to every key zone with the same layer count ({{ store.layerCount }})</label>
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
      <div class="panel text-fg-dim flex-1" v-else>Open a .elmulti file to edit it.</div>
    </div>
  </div>
</template>
