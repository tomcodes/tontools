<script setup lang="ts">
import { Link, RefreshCw, TriangleAlert, X } from "lucide-vue-next";
import { onMounted, onUnmounted, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { useRelinkStore } from "../stores/relink";
import { useCardStore } from "../stores/card";
import { openTool } from "../nav";
import NoCard from "../components/NoCard.vue";
import type { MissingFile, ProjectRepair } from "../types";

const store = useRelinkStore();
const card = useCardStore();
onMounted(store.detect);

const fileName = (p: string) => p.split("/").pop() ?? p;
const folderOf = (p: string) => p.split("/").slice(0, -1).join("/");
const slotText = (m: MissingFile) => (m.wavetable ? `wavetable ${m.pool_slot ?? m.id}` : m.pool_slot ? `sample ${m.pool_slot}` : `sample #${m.id}`);

const LEAVE = "";
const PICK = "\u0000pick";

/** The options of a row: its same-name files, the file picked by hand if it is not one of them. */
function options(p: ProjectRepair, m: MissingFile): string[] {
  const chosen = store.choice(p, m);
  return chosen && !m.candidates.includes(chosen) ? [...m.candidates, chosen] : m.candidates;
}

const pickError = ref<string | null>(null);

async function onSelect(p: ProjectRepair, m: MissingFile, value: string, el: HTMLSelectElement) {
  pickError.value = null;
  if (value !== PICK) {
    store.choose(p, m, value || null);
    return;
  }
  el.value = store.choice(p, m) ?? LEAVE; // the select shows the old value until a file is picked
  const root = store.card;
  if (!root) return;
  const picked = await open({ title: `A file for ${fileName(m.path)}`, defaultPath: root, filters: [{ name: "Audio", extensions: ["wav", "aif", "aiff", "flac"] }] });
  if (typeof picked !== "string") return;
  const norm = (s: string) => s.replaceAll("\\", "/").replace(/\/+$/, "");
  const base = norm(root) + "/";
  const path = norm(picked);
  const rel = path.startsWith(base) ? path.slice(base.length) : null;
  if (!rel || !/^(User|Elektron)\//.test(rel)) {
    pickError.value = "Pick a file on the card, under User or Elektron: the Tonverk only finds files there.";
    return;
  }
  store.choose(p, m, rel);
}

// The warning shown before anything is written.
const confirming = ref(false);
const accepted = ref(false);
function askToApply() {
  accepted.value = false;
  confirming.value = true;
}
async function apply() {
  if (!accepted.value) return;
  confirming.value = false;
  await store.apply();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && confirming.value) confirming.value = false;
}
onMounted(() => window.addEventListener("keydown", onKey));
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <div class="flex gap-5 items-start">
      <div class="flex flex-col gap-2.5 min-w-0 w-80 shrink-0">
        <NoCard v-if="!store.card" />
        <div class="panel flex flex-col gap-2.5" v-else>
          <h3>Relink Missing Files</h3>
          <div class="text-fg-dim">
            Projects keep the path of every sample they use. When a sample is moved or renamed on the card, the project no longer finds it.
            This tool points the project at the file where it is now, without touching anything else in the project.
          </div>
          <div class="msg msg-warn flex gap-2 items-start">
            <TriangleAlert class="icon shrink-0 mt-0.5" />
            <span>Experimental: this writes into the project files on the card. Back up the card first, and do it with the card out of the Tonverk.</span>
          </div>
          <button class="justify-start" @click="openTool('sd_backup')">Back up the card first…</button>
          <div class="msg msg-warn" v-if="card.readOnly">The card is mounted read-only, nothing can be changed. Unlock the SD card (the switch on its side) or remount the disk read-write, then refresh.</div>
          <div class="flex gap-2.5 items-center mt-2.5">
            <button class="primary" :disabled="card.readOnly || !store.pendingCount || store.applying || store.loading" @click="askToApply">
              <Link class="icon" />{{ store.applying ? "Relinking…" : `Relink ${store.pendingCount} file(s)…` }}
            </button>
            <button :disabled="store.loading || store.applying" @click="store.load()"><RefreshCw class="icon" />Refresh</button>
          </div>
          <div v-for="r in store.results" :key="r.project" class="msg" :class="r.ok ? 'msg-ok' : 'msg-err'">
            <b>{{ r.project }}</b>: {{ r.text }}
          </div>
          <div class="text-fg-dim" v-if="store.results.some((r) => r.ok)">
            The Tonverk takes the change into the project the next time it opens it. Open each project on the Tonverk, check it plays,
            and save it.
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2.5 min-w-0 flex-1">
        <div class="msg msg-err" v-if="store.error">{{ store.error }}</div>
        <div class="msg msg-err" v-if="pickError">{{ pickError }}</div>
        <div class="text-fg-dim" v-if="store.loading && !store.plan">Reading the projects and looking for the missing files…</div>
        <div class="panel text-fg-dim" v-else-if="store.plan && !store.plan.projects.length">Every project finds its samples and wavetables. Nothing to relink.</div>

        <div class="panel flex flex-col gap-2.5" v-for="p in store.plan?.projects ?? []" :key="p.dir">
          <h3 class="flex items-baseline gap-2">
            {{ p.name }}
            <span class="text-fg-dim text-[12px] font-normal normal-case tracking-normal" v-if="p.firmware">firmware {{ p.firmware }}</span>
          </h3>
          <div class="msg msg-warn" v-if="p.blocked">{{ p.blocked }}</div>
          <div class="flex flex-col gap-2" v-if="p.missing.length">
            <div
              v-for="m in p.missing"
              :key="(m.wavetable ? 'w' : 's') + m.id"
              class="grid grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)] gap-3 items-center"
              :class="{ 'opacity-55': p.blocked }"
            >
              <div class="min-w-0">
                <div class="truncate" :title="m.path">{{ fileName(m.path) }}</div>
                <div class="text-fg-dim text-[12px] truncate" :title="m.path">
                  {{ slotText(m) }} · was in {{ folderOf(m.path) || "the card root" }}<template v-if="m.played_on.length"> · plays on {{ m.played_on.slice(0, 2).join(", ") }}<template v-if="m.played_on.length > 2"> and {{ m.played_on.length - 2 }} more</template></template><template v-else> · no track plays it</template>
                </div>
              </div>
              <select
                class="min-w-0 w-full"
                :disabled="!!p.blocked || store.applying"
                :value="store.choice(p, m) ?? LEAVE"
                @change="onSelect(p, m, ($event.target as HTMLSelectElement).value, $event.target as HTMLSelectElement)"
              >
                <option :value="LEAVE">Leave it missing</option>
                <option v-for="c in options(p, m)" :key="c" :value="c">{{ c }}</option>
                <option :value="PICK">Choose a file on the card…</option>
              </select>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div v-if="confirming" class="fixed inset-0 bg-[rgb(0_0_0/.55)] flex items-center justify-center z-50" @click.self="confirming = false">
      <div class="w-[560px] max-w-[calc(100vw-40px)] bg-bg-2 border border-bad rounded-[10px] px-[22px] py-5 flex flex-col gap-3 [&_p]:m-0 [&_p]:leading-normal" role="dialog" aria-label="Before relinking">
        <div class="flex items-center justify-between">
          <h2 class="m-0 text-xl tracking-[.04em] flex items-center gap-2 text-bad"><TriangleAlert class="w-6 h-6" />Read this before relinking</h2>
          <button class="bg-transparent border-none text-fg-dim hover:bg-transparent hover:text-fg" @click="confirming = false" aria-label="Close"><X class="icon" /></button>
        </div>
        <p>
          Tontools is about to write into the project files of {{ store.pending.length }} project(s) on the card, to relink
          {{ store.pendingCount }} file(s).
        </p>
        <p>
          The Tonverk's project format is not documented by Elektron. What Tontools writes follows how the device stores its projects, as far as
          it could be worked out from real projects, and is checked by reading the project back. It may still be wrong for your projects or
          your firmware, and <b>a project could become unreadable</b>.
        </p>
        <ul class="m-0 pl-5 flex flex-col gap-1">
          <li>Back up the whole card before going on, and keep that backup until you have checked every project on the Tonverk.</li>
          <li>Do it with the card out of the Tonverk.</li>
          <li>Then open each project on the Tonverk, check it plays, and save it.</li>
        </ul>
        <p class="text-fg-dim text-xs">
          Tontools is an unofficial project, not affiliated with or endorsed by Elektron, provided as is, without warranty of any kind.
        </p>
        <label class="flex gap-2.5 items-start cursor-pointer p-2.5 rounded-md border border-line bg-bg-3">
          <input type="checkbox" v-model="accepted" class="mt-1" />
          <span>I have a backup of my card. I understand this may damage my projects, and I take full responsibility: Tontools and its author accept none.</span>
        </label>
        <div class="flex gap-2.5 justify-end">
          <button @click="confirming = false">Cancel</button>
          <button class="primary" :disabled="!accepted" @click="apply"><Link class="icon" />Relink {{ store.pendingCount }} file(s)</button>
        </div>
      </div>
    </div>
  </div>
</template>
