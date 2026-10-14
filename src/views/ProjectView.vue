<script setup lang="ts">
import { Copy, FolderOpen, Pencil, RefreshCw } from "lucide-vue-next";
import { computed, onMounted, ref } from "vue";
import { open as pickDir } from "@tauri-apps/plugin-dialog";
import { useProjectStore } from "../stores/project";
import { formatBytes, noteName } from "../format";
import type { ProjectMapping } from "../types";

const store = useProjectStore();
onMounted(store.detect);

async function pickUserDir() {
  const dir = await pickDir({ directory: true, title: "Pick the User folder of the SD card" });
  if (typeof dir === "string") store.setUserDir(dir);
}

async function pickProject() {
  const dir = await pickDir({ directory: true, title: "Pick a project folder" });
  if (typeof dir === "string") store.open(dir);
}

const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;

function layersSummary(m: ProjectMapping): string {
  const counts = new Set(m.key_zones.map((z) => z.velocity_layers.length));
  return counts.size === 1 ? String([...counts][0]) : `${Math.min(...counts)}–${Math.max(...counts)}`;
}

function keyRange(m: ProjectMapping): string {
  if (!m.key_zones.length) return "";
  const pitches = m.key_zones.map((z) => z.pitch);
  return `${noteName(Math.min(...pitches))} – ${noteName(Math.max(...pitches))}`;
}

function samplePath(id: number | null): string {
  if (id === null) return "";
  return store.info?.samples.find((s) => s.id === id)?.path ?? `#${id}`;
}

const formatDate = (secs: number | null) =>
  secs === null ? "unknown" : new Date(secs * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

/** Number of multi-samples sharing this name: each track load keeps its own copy. */
function instances(m: ProjectMapping): number {
  return store.info?.mappings.filter((x) => x.name === m.name).length ?? 1;
}

/** Why a new name cannot be used, or null. Mirrors the Rust checks so the button tells before trying. */
function nameProblem(raw: string): string | null {
  const name = raw.trim();
  if (!name) return null;
  if (/[\\/]/.test(name)) return "The name cannot contain / or \\.";
  const taken = store.projects.some((p) => baseName(p).toLowerCase() === name.toLowerCase());
  if (taken) return name.toLowerCase() === baseName(store.selected ?? "").toLowerCase() ? "That is the current name of this project." : "A project with this name already exists.";
  return null;
}

const copyName = ref("");
const copying = ref(false);
const copyNameProblem = computed(() => nameProblem(copyName.value));
async function duplicate() {
  if (!copyName.value.trim() || copyNameProblem.value || copying.value) return;
  copying.value = true;
  try {
    await store.duplicate(copyName.value);
    if (!store.error) copyName.value = "";
  } finally {
    copying.value = false;
  }
}

const newName = ref("");
const renaming = ref(false);
const newNameProblem = computed(() => nameProblem(newName.value));
async function rename() {
  if (!newName.value.trim() || newNameProblem.value || renaming.value || store.selectedIsActive) return;
  renaming.value = true;
  try {
    await store.rename(newName.value);
    if (!store.error) newName.value = "";
  } finally {
    renaming.value = false;
  }
}

function toggle(id: number) {
  store.openMapping = store.openMapping === id ? null : id;
}
</script>

<template>
  <div class="screen">
    <div class="row">
      <div class="col" style="width: 320px; flex-shrink: 0">
        <div class="panel col">
          <h3>SD Card · User folder</h3>
          <div v-if="store.cards.length" class="col" style="gap: 6px">
            <button
              v-for="c in store.cards"
              :key="c.root"
              :class="{ primary: store.userDir === c.user_dir }"
              @click="store.setUserDir(c.user_dir)"
              style="text-align: left"
            >
              {{ c.label }} <span class="dim mono">{{ c.user_dir }}</span>
            </button>
          </div>
          <div v-else class="dim">No Tonverk SD card detected. Plug it in and refresh, or locate the User folder by hand.</div>
          <div class="actions">
            <button @click="store.detect()"><RefreshCw class="icon" />Refresh</button>
            <button @click="pickUserDir"><FolderOpen class="icon" />Locate User folder…</button>
          </div>
          <div class="dim mono ellipsis" v-if="store.userDir" :title="store.userDir">{{ store.userDir }}</div>
        </div>

        <div class="panel col">
          <h3>Projects</h3>
          <div v-if="store.projects.length" class="col" style="gap: 6px">
            <button
              v-for="p in store.projects"
              :key="p"
              :class="{ primary: store.selected === p }"
              @click="store.open(p)"
              style="text-align: left"
            >
              {{ baseName(p) }} <span class="dim" v-if="store.isActive(p)" title="Currently loaded on the Tonverk">· active</span>
            </button>
          </div>
          <div v-else-if="store.userDir" class="dim">No project found in this User folder.</div>
          <div v-else class="dim">Pick the User folder to list its projects.</div>
          <div class="actions">
            <button @click="pickProject"><FolderOpen class="icon" />Open project folder…</button>
          </div>
          <div class="dim">Inspection is read only.</div>
        </div>

        <div class="panel col" v-if="store.info">
          <h3>Rename</h3>
          <div class="dim" v-if="store.selectedIsActive">
            This project is loaded on the Tonverk, which remembers it by name: load another project on the device
            before renaming this one.
          </div>
          <template v-else>
            <div class="dim">Renames the project folder. Do this with the card out of the Tonverk.</div>
            <input v-model="newName" placeholder="New project name" @keydown.enter="rename" :disabled="renaming" />
            <div class="msg warn" v-if="newNameProblem">{{ newNameProblem }}</div>
            <div class="actions">
              <button class="primary" :disabled="!newName.trim() || !!newNameProblem || renaming" @click="rename">
                <Pencil class="icon" />
                {{ renaming ? "Renaming…" : "Rename project" }}
              </button>
            </div>
          </template>
        </div>

        <div class="panel col" v-if="store.info">
          <h3>Duplicate</h3>
          <div class="dim">
            Copies the whole project folder next to the original. Samples are not copied: both projects share them.
            Do this with the card out of the Tonverk, and check it shows up in the project list on the machine.
          </div>
          <input v-model="copyName" placeholder="New project name" @keydown.enter="duplicate" :disabled="copying" />
          <div class="msg warn" v-if="copyNameProblem">{{ copyNameProblem }}</div>
          <div class="actions">
            <button class="primary" :disabled="!copyName.trim() || !!copyNameProblem || copying" @click="duplicate">
              <Copy class="icon" />
              {{ copying ? "Copying…" : "Duplicate project" }}
            </button>
          </div>
        </div>
      </div>

      <div class="col" style="flex: 1">
        <div class="msg err" v-if="store.error">{{ store.error }}</div>
        <div class="dim" v-if="store.loading">Reading project…</div>

        <template v-if="store.info">
          <div class="stats">
            <div class="stat">
              <div class="value mono">{{ store.info.mappings.length }}</div>
              <div class="label">multi-samples</div>
            </div>
            <div class="stat">
              <div class="value mono">{{ store.info.samples.length }}</div>
              <div class="label">samples referenced</div>
            </div>
            <div class="stat" :class="{ bad: store.info.missing_samples }">
              <div class="value mono">{{ store.info.missing_samples }}</div>
              <div class="label">missing from the card</div>
            </div>
          </div>
          <div class="panel">
            <div class="facts">
              <span class="dim">Project</span><span>{{ store.info.name }} <span class="dim mono">{{ store.info.version_tag }}</span></span>
              <span class="dim">Created</span><span>{{ formatDate(store.info.created) }}</span>
              <span class="dim">Last saved</span><span>{{ formatDate(store.info.last_saved) }}</span>
              <span class="dim">Project folder</span><span class="mono">{{ formatBytes(store.info.project_bytes) }}</span>
              <span class="dim">User samples</span>
              <span class="mono">{{ store.info.user_sample_count }} files · {{ formatBytes(store.info.user_sample_bytes) }}</span>
              <span class="dim">Factory samples</span>
              <span class="mono">{{ store.info.factory_sample_count }} files · {{ formatBytes(store.info.factory_sample_bytes) }}</span>
              <span class="dim">Sequencer</span>
              <span class="mono">{{ store.info.patterns }} pattern(s) · {{ store.info.sequences }} sequence(s) · {{ store.info.songs }} song(s)</span>
            </div>
          </div>
          <div class="msg warn" v-for="w in store.info.warnings" :key="w">{{ w }}</div>

          <div class="panel col" v-if="store.missing.length">
            <h3>Missing samples</h3>
            <div class="dim">Referenced by the project but not found on the card. The Tonverk will play silence for these.</div>
            <div class="list mono">
              <div v-for="s in store.missing" :key="s.id" class="ellipsis" :title="s.path">{{ s.path }}</div>
            </div>
          </div>

          <div class="panel col">
            <h3>Multi-samples</h3>
            <div class="dim" v-if="!store.info.mappings.length">This project uses no multi-sample.</div>
            <table class="table" v-else>
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Loaded from</th>
                  <th>Key range</th>
                  <th class="num">Key zones</th>
                  <th class="num">Layers</th>
                  <th class="num">Slots</th>
                  <th class="num">Samples</th>
                </tr>
              </thead>
              <tbody>
                <template v-for="m in store.info.mappings" :key="m.id">
                  <tr class="clickable" @click="toggle(m.id)">
                    <td>{{ m.name || "(unnamed)" }} <span class="dim" v-if="instances(m) > 1" title="Loaded on several tracks, each with its own copy">×{{ instances(m) }}</span></td>
                    <td class="mono ellipsis" :class="{ bad: m.source_exists === false }" :title="m.loaded_from ?? ''">
                      <template v-if="m.loaded_from">{{ m.loaded_from }}<template v-if="m.source_exists === false"> (missing)</template></template>
                      <span class="dim" v-else>—</span>
                    </td>
                    <td class="mono">{{ keyRange(m) }}</td>
                    <td class="num mono">{{ m.key_zones.length }}</td>
                    <td class="num mono">{{ layersSummary(m) }}</td>
                    <td class="num mono">{{ m.slot_count }}</td>
                    <td class="num mono">{{ m.sample_ids.length }}</td>
                  </tr>
                  <tr v-if="store.openMapping === m.id">
                    <td colspan="7">
                      <div class="zones mono">
                        <div v-for="(z, zi) in m.key_zones" :key="zi" class="zone">
                          <div class="zone-head">
                            {{ noteName(z.pitch) }} <span class="dim">key center {{ z.key_center.toFixed(1) }}</span>
                          </div>
                          <div v-for="(l, li) in z.velocity_layers" :key="li" class="layer">
                            <span class="dim">v{{ l.nominal_velocity }}</span>
                            <template v-for="(s, si) in l.sample_slots" :key="si">
                              <span class="ellipsis" :title="samplePath(s.sample_id)">{{ samplePath(s.sample_id) }}</span>
                              <span class="dim">
                                <template v-if="s.loop_mode && s.loop_mode !== 'Off'">loop {{ s.loop_mode }} {{ s.loop_start }}–{{ s.loop_end }}<template v-if="s.loop_crossfade"> xf {{ s.loop_crossfade }}</template></template>
                                <template v-if="s.trim_start !== null || s.trim_end !== null"> trim {{ s.trim_start ?? 0 }}–{{ s.trim_end ?? "end" }}</template>
                              </span>
                            </template>
                          </div>
                        </div>
                      </div>
                    </td>
                  </tr>
                </template>
              </tbody>
            </table>
          </div>

          <div class="panel col">
            <h3>Samples</h3>
            <div class="dim">
              Every sample the project knows about, with the number of multi-sample slots pointing at it. A count of 0
              means the sample is used elsewhere in the project, such as a drum set or a preset.
            </div>
            <table class="table">
              <thead>
                <tr>
                  <th>Path on the card</th>
                  <th class="num">Slots</th>
                  <th>On card</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="s in store.info.samples" :key="s.id" :class="{ missing: s.exists === false }">
                  <td class="mono ellipsis" :title="s.path">{{ s.path }}</td>
                  <td class="num mono">{{ s.slot_uses }}</td>
                  <td>{{ s.exists === null ? "?" : s.exists ? "yes" : "missing" }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
        <div class="dim" v-else-if="!store.loading && !store.error">Pick a project to see what it references.</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.stat.bad .value { color: var(--bad); }
.facts { display: grid; grid-template-columns: auto 1fr; gap: 3px 16px; }
.list { max-height: 200px; overflow: auto; background: var(--bg-3); border-radius: 4px; padding: 8px 10px; font-size: 12px; line-height: 1.5; }
.table { width: 100%; border-collapse: collapse; font-size: 12px; table-layout: fixed; }
.table th { text-align: left; color: var(--fg-dim); font-weight: 500; padding: 4px 6px; border-bottom: 1px solid var(--line); }
.table td { padding: 4px 6px; border-bottom: 1px solid var(--bg-3); vertical-align: top; }
.table .num { text-align: right; width: 72px; }
.table th:nth-child(3):last-child, .table td:nth-child(3):last-child { width: 72px; }
.table tr.clickable { cursor: pointer; }
.table tr.clickable:hover td { background: var(--bg-3); }
.table tr.missing td, .table td.bad { color: var(--bad); }
.zones { display: flex; flex-direction: column; gap: 6px; max-height: 360px; overflow: auto; font-size: 11px; }
.zone-head { font-weight: 600; margin-bottom: 2px; }
.layer { display: grid; grid-template-columns: 40px 1fr auto; gap: 0 10px; align-items: baseline; }
</style>
