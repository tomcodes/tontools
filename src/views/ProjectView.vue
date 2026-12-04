<script setup lang="ts">
import { Copy, FolderOpen, Pencil } from "lucide-vue-next";
import { computed, onMounted, ref } from "vue";
import { open as pickDir } from "@tauri-apps/plugin-dialog";
import { useProjectStore } from "../stores/project";
import NoCard from "../components/NoCard.vue";
import { formatBytes, noteName } from "../format";
import type { ProjectMapping, SoundUse } from "../types";

const store = useProjectStore();
onMounted(store.detect);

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

/** "A01 track 3", "A05 track 5 subtrack 2": where a sound plays, for a table cell. */
function place(u: SoundUse): string {
  let s = `${u.pattern} track ${u.track}`;
  if (u.subtrack !== null) s += ` subtrack ${u.subtrack}`;
  if (u.oscillator !== null) s += ` oscillator ${u.oscillator}`;
  return s;
}
const places = (uses: SoundUse[]) => uses.map(place).join(", ");
const placesTitle = (uses: SoundUse[]) => uses.map((u) => `${place(u)} (${u.machine})`).join("\n");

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
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <NoCard v-if="!store.card" />

        <div class="panel flex flex-col gap-2.5">
          <h3>Projects</h3>
          <div v-if="store.projects.length" class="flex flex-col gap-1.5">
            <button
              v-for="p in store.projects"
              :key="p"
              class="justify-start text-left"
              :class="{ primary: store.selected === p }"
              @click="store.open(p)"
            >
              {{ baseName(p) }} <span class="text-fg-dim" v-if="store.isActive(p)" title="Currently loaded on the Tonverk">· active</span>
            </button>
          </div>
          <div v-else-if="store.card" class="text-fg-dim">No project found on this card.</div>
          <div v-else class="text-fg-dim">Pick the card in the top bar to list its projects, or open a project folder by hand.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button @click="pickProject"><FolderOpen class="icon" />Open project folder…</button>
          </div>
          <div class="text-fg-dim">Inspection is read only.</div>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.info">
          <h3>Rename</h3>
          <div class="text-fg-dim" v-if="store.selectedIsActive">
            This project is loaded on the Tonverk, which remembers it by name: load another project on the device
            before renaming this one.
          </div>
          <template v-else>
            <div class="text-fg-dim">Renames the project folder. Do this with the card out of the Tonverk.</div>
            <div class="msg msg-warn" v-if="store.readOnly">The card is mounted read-only. Unlock the SD card (the switch on its side) or remount the disk read-write, then open the project again.</div>
            <input v-model="newName" placeholder="New project name" @keydown.enter="rename" :disabled="renaming" />
            <div class="msg msg-warn" v-if="newNameProblem">{{ newNameProblem }}</div>
            <div class="flex gap-2.5 items-center mt-2.5">
              <button class="primary" :disabled="store.readOnly || !newName.trim() || !!newNameProblem || renaming" @click="rename">
                <Pencil class="icon" />
                {{ renaming ? "Renaming…" : "Rename project" }}
              </button>
            </div>
          </template>
        </div>

        <div class="panel flex flex-col gap-2.5" v-if="store.info">
          <h3>Duplicate</h3>
          <div class="text-fg-dim">
            Copies the whole project folder next to the original. Samples are not copied: both projects share them.
            Do this with the card out of the Tonverk, and check it shows up in the project list on the machine.
          </div>
          <div class="msg msg-warn" v-if="store.readOnly">The card is mounted read-only. Unlock the SD card (the switch on its side) or remount the disk read-write, then open the project again.</div>
          <input v-model="copyName" placeholder="New project name" @keydown.enter="duplicate" :disabled="copying" />
          <div class="msg msg-warn" v-if="copyNameProblem">{{ copyNameProblem }}</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="store.readOnly || !copyName.trim() || !!copyNameProblem || copying" @click="duplicate">
              <Copy class="icon" />
              {{ copying ? "Copying…" : "Duplicate project" }}
            </button>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="panel flex flex-col gap-2.5" v-if="store.loading || store.readingActive">
          <div class="progress"><div class="bar" :style="{ width: store.percent + '%' }"></div></div>
          <div class="text-fg-dim tabular-nums">
            {{ store.progress?.phase ?? (store.loading ? "Reading project" : "Reading the project loaded on the Tonverk") }}…
            <template v-if="store.progress?.total">{{ formatBytes(store.progress.done) }} / {{ formatBytes(store.progress.total) }} · {{ store.percent }}%</template>
          </div>
        </div>

        <template v-if="store.info">
          <div class="grid grid-cols-3 gap-3">
            <div class="stat">
              <div class="stat-value">{{ store.info.mappings.length }}</div>
              <div class="stat-label">multi-samples</div>
            </div>
            <div class="stat">
              <div class="stat-value">{{ store.info.samples.length }}</div>
              <div class="stat-label">samples referenced<template v-if="store.info.wavetables.length"> · {{ store.info.wavetables.length }} wavetable(s)</template></div>
            </div>
            <div class="stat">
              <div class="stat-value" :class="{ 'text-bad': store.info.missing_samples }">{{ store.info.missing_samples }}</div>
              <div class="stat-label">missing from the card</div>
            </div>
          </div>
          <div class="panel">
            <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-[3px]">
              <span class="text-fg-dim">Project</span><span>{{ store.info.name }} <span class="text-fg-dim tabular-nums">{{ store.info.version_tag }}</span></span>
              <span class="text-fg-dim">Saved by firmware</span><span>{{ store.info.firmware ?? "unknown" }}</span>
              <span class="text-fg-dim">Created</span><span>{{ formatDate(store.info.created) }}</span>
              <span class="text-fg-dim">Last saved</span><span>{{ formatDate(store.info.last_saved) }}</span>
              <span class="text-fg-dim">Project folder</span><span class="tabular-nums">{{ formatBytes(store.info.project_bytes) }}</span>
              <span class="text-fg-dim">User samples</span>
              <span class="tabular-nums">{{ store.info.user_sample_count }} files · {{ formatBytes(store.info.user_sample_bytes) }}</span>
              <span class="text-fg-dim">Factory samples</span>
              <span class="tabular-nums">{{ store.info.factory_sample_count }} files · {{ formatBytes(store.info.factory_sample_bytes) }}</span>
              <span class="text-fg-dim">Sequencer</span>
              <span class="tabular-nums">{{ store.info.patterns }} pattern(s) · {{ store.info.sequences }} sequence(s) · {{ store.info.songs }} song(s)</span>
            </div>
          </div>
          <div class="msg msg-warn" v-for="w in store.info.warnings" :key="w">{{ w }}</div>
          <div class="msg msg-warn" v-if="store.info.version_tag === 'ProjectV15'">
            Saved before firmware 1.5.0. The first time 1.5.0 opens this project, it converts it to its new format for good: back up
            the card before opening it on 1.5.0.
          </div>

          <div class="panel flex flex-col gap-2.5" v-if="store.info.unknown_sounds.length">
            <h3>Sounds the project no longer holds</h3>
            <div class="text-fg-dim">
              These tracks point at a pool slot or instrument the project does not have, so they most likely play nothing. Read from
              each pattern's sound settings the way Tontools understands them (Elektron does not document this).
            </div>
            <div class="list-box max-h-50 tabular-nums">
              <div v-for="u in store.info.unknown_sounds" :key="u.label" class="flex gap-2.5" :title="placesTitle(u.uses)">
                <span class="w-36 shrink-0">{{ u.label }}</span>
                <span class="truncate text-fg-dim">{{ places(u.uses) }}</span>
              </div>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5" v-if="store.missing.length">
            <h3>Missing samples</h3>
            <div class="text-fg-dim">
              Referenced by the project but not found on the card. The Tonverk will play silence for these, unless no track plays them: those
              only sit in the project's pool (sample locks on sequencer steps are not read).
            </div>
            <div class="list-box max-h-50 tabular-nums">
              <div v-for="s in store.missing" :key="s.path" class="flex gap-2.5" :title="s.path">
                <span class="w-10 shrink-0 text-fg-dim">{{ s.pool_slot ?? "" }}</span>
                <span class="truncate flex-1">{{ s.path }}</span>
                <span class="text-fg-dim shrink-0" v-if="!s.uses.length && store.info.mappings_decoded">no track plays it</span>
              </div>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <h3>Multi-samples</h3>
            <div class="text-fg-dim" v-if="!store.info.mappings.length">This project uses no multi-sample.</div>
            <table class="table" v-else>
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Played on</th>
                  <th>Loaded from</th>
                  <template v-if="store.info.mappings_decoded">
                    <th>Key range</th>
                    <th class="num">Key zones</th>
                    <th class="num">Layers</th>
                    <th class="num">Slots</th>
                    <th class="num">Samples</th>
                  </template>
                </tr>
              </thead>
              <tbody>
                <template v-for="m in store.info.mappings" :key="m.id">
                  <tr :class="{ 'cursor-pointer hover:[&>td]:bg-bg-3': store.info.mappings_decoded }" @click="store.info.mappings_decoded && toggle(m.id)">
                    <td>{{ m.name || "(unnamed)" }} <span class="text-fg-dim" v-if="instances(m) > 1" title="Loaded on several tracks, each with its own copy">×{{ instances(m) }}</span></td>
                    <td class="tabular-nums truncate" :title="placesTitle(m.uses)">
                      <template v-if="m.uses.length">{{ places(m.uses) }}</template>
                      <span class="text-fg-dim" v-else>—</span>
                    </td>
                    <td class="tabular-nums truncate" :class="{ 'text-bad': m.source_exists === false }" :title="m.loaded_from ?? ''">
                      <template v-if="m.loaded_from">{{ m.loaded_from }}<template v-if="m.source_exists === false"> (missing)</template></template>
                      <span class="text-fg-dim" v-else>—</span>
                    </td>
                    <template v-if="store.info.mappings_decoded">
                      <td class="tabular-nums">{{ keyRange(m) }}</td>
                      <td class="num tabular-nums">{{ m.key_zones.length }}</td>
                      <td class="num tabular-nums">{{ layersSummary(m) }}</td>
                      <td class="num tabular-nums">{{ m.slot_count }}</td>
                      <td class="num tabular-nums">{{ m.sample_ids.length }}</td>
                    </template>
                  </tr>
                  <tr v-if="store.openMapping === m.id">
                    <td colspan="8">
                      <div class="flex flex-col gap-1.5 max-h-90 overflow-auto text-[11px] tabular-nums">
                        <div v-for="(z, zi) in m.key_zones" :key="zi">
                          <div class="font-semibold mb-0.5">
                            {{ noteName(z.pitch) }} <span class="text-fg-dim">key center {{ z.key_center.toFixed(1) }}</span>
                          </div>
                          <div v-for="(l, li) in z.velocity_layers" :key="li" class="grid grid-cols-[40px_1fr_auto] gap-x-2.5 items-baseline">
                            <span class="text-fg-dim">v{{ l.nominal_velocity }}</span>
                            <template v-for="(s, si) in l.sample_slots" :key="si">
                              <span class="truncate" :title="samplePath(s.sample_id)">{{ samplePath(s.sample_id) }}</span>
                              <span class="text-fg-dim">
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

          <div class="panel flex flex-col gap-2.5">
            <h3>Samples</h3>
            <div class="text-fg-dim" v-if="store.info.mappings_decoded">
              Every sample the project knows about, the patterns and tracks that play it, and the number of multi-sample
              slots pointing at it.
            </div>
            <div class="text-fg-dim" v-else>Every sample the project knows about, and the patterns and tracks that play it.</div>
            <div class="text-fg-dim">
              Patterns and tracks are read from each pattern's sound settings, the way Tontools understands them: Elektron does not
              document this. A sample with none may still be kept by the project, for example after its track changed sound.
            </div>
            <table class="table">
              <thead>
                <tr>
                  <th class="w-[52px]" title="Slot in the project's sample pool, as the Tonverk shows it">Pool</th>
                  <th>Path on the card</th>
                  <th>Played on</th>
                  <th class="num" v-if="store.info.mappings_decoded">Slots</th>
                  <th class="w-[72px]">On card</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="s in store.info.samples" :key="s.id" :class="{ 'text-bad': s.exists === false }">
                  <td class="tabular-nums" :title="s.pool_slot ? '' : 'Loaded with a multi-sample or drum set, outside the pool'">{{ s.pool_slot ?? "—" }}</td>
                  <td class="tabular-nums truncate" :title="s.path">{{ s.path }}</td>
                  <td class="tabular-nums truncate" :title="placesTitle(s.uses)">
                    <template v-if="s.uses.length">{{ places(s.uses) }}</template>
                    <span class="text-fg-dim" v-else>—</span>
                  </td>
                  <td class="num tabular-nums" v-if="store.info.mappings_decoded">{{ s.slot_uses }}</td>
                  <td>{{ s.exists === null ? "?" : s.exists ? "yes" : "missing" }}</td>
                </tr>
              </tbody>
            </table>
          </div>

          <div class="panel flex flex-col gap-2.5" v-if="store.info.wavetables.length">
            <h3>Wavetables</h3>
            <div class="text-fg-dim">Wavetables the project uses.</div>
            <table class="table">
              <thead>
                <tr>
                  <th class="w-[52px]" title="Slot in the project's wavetable pool, as the Tonverk shows it">Pool</th>
                  <th>Path on the card</th>
                  <th>Played on</th>
                  <th class="w-[72px]">On card</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="w in store.info.wavetables" :key="w.id" :class="{ 'text-bad': w.exists === false }">
                  <td class="tabular-nums">{{ w.pool_slot ?? "—" }}</td>
                  <td class="tabular-nums truncate" :title="w.path">{{ w.path }}</td>
                  <td class="tabular-nums truncate" :title="placesTitle(w.uses)">
                    <template v-if="w.uses.length">{{ places(w.uses) }}</template>
                    <span class="text-fg-dim" v-else>—</span>
                  </td>
                  <td>{{ w.exists === null ? "?" : w.exists ? "yes" : "missing" }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
        <div class="text-fg-dim" v-else-if="!store.loading && !store.error">Pick a project to see what it references.</div>
      </div>
    </div>
  </div>
</template>
