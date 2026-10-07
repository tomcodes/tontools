import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api, editApi } from "../api";
import type { ElMulti, KeyZone, SampleSlot, WavInfo } from "../types";

export const useEditStore = defineStore("edit", () => {
  const path = ref<string | null>(null);
  const dir = ref<string | null>(null);
  const multi = ref<ElMulti | null>(null);
  const zoneIdx = ref(0);
  const error = ref<string | null>(null);
  const saved = ref<string | null>(null);
  const dirty = ref(false);
  const sampleInfos = ref<Record<string, WavInfo>>({});
  const applyToAllZones = ref(true);

  const zones = computed<KeyZone[]>(() => multi.value?.["key-zones"] ?? []);
  const zone = computed<KeyZone | null>(() => zones.value[zoneIdx.value] ?? null);
  const layerCount = computed(() => zone.value?.["velocity-layers"].length ?? 0);

  async function load(p: string) {
    try {
      const loaded = await editApi.loadElmulti(p);
      path.value = loaded.path;
      dir.value = loaded.dir;
      multi.value = loaded.multi;
      zoneIdx.value = 0;
      error.value = null;
      saved.value = null;
      dirty.value = false;
      sampleInfos.value = {};
    } catch (e) {
      error.value = String(e);
    }
  }

  function samplePath(slot: SampleSlot) {
    return `${dir.value}/${slot.sample}`;
  }

  async function infoFor(slot: SampleSlot): Promise<WavInfo | null> {
    const key = slot.sample;
    if (sampleInfos.value[key]) return sampleInfos.value[key];
    try {
      const info = await editApi.sampleInfo(samplePath(slot));
      sampleInfos.value = { ...sampleInfos.value, [key]: info };
      return info;
    } catch {
      return null;
    }
  }

  function touch() {
    dirty.value = true;
    saved.value = null;
  }

  /** Sets the lower bound (0..127) of layer `li` of the current zone, and of every
   *  zone with the same layer count when `applyToAllZones` is on. Clamped between neighbours. */
  function setThreshold(li: number, value127: number) {
    const z = zone.value;
    if (!z || li === 0) return;
    const targets = applyToAllZones.value
      ? zones.value.filter((k) => k["velocity-layers"].length === layerCount.value)
      : [z];
    for (const k of targets) {
      const layers = k["velocity-layers"];
      const lo = Math.round(layers[li - 1].velocity * 127) + 1;
      const hi = li + 1 < layers.length ? Math.round(layers[li + 1].velocity * 127) - 1 : 127;
      const v = Math.min(hi, Math.max(lo, Math.round(value127)));
      layers[li].velocity = Math.round((v / 127) * 1e7) / 1e7;
    }
    touch();
  }

  async function save() {
    if (!path.value || !multi.value) return;
    try {
      await editApi.saveElmulti(path.value, multi.value);
      saved.value = path.value;
      dirty.value = false;
      error.value = null;
    } catch (e) {
      error.value = String(e);
    }
  }

  function play(slot: SampleSlot) {
    api.playSample(samplePath(slot));
  }

  return {
    path, dir, multi, zoneIdx, zone, zones, layerCount, error, saved, dirty, applyToAllZones,
    load, infoFor, samplePath, touch, setThreshold, save, play,
  };
});
