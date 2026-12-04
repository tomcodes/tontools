<script setup lang="ts">
import { Check, Dice5, Dices, LoaderCircle, Lock, LockOpen, Replace, Save, Search, X } from "lucide-vue-next";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import NoCard from "../components/NoCard.vue";
import { keyLabel } from "../keyboardLayout";
import { useCardStore } from "../stores/card";
import { KIT_COUNTS, PAD_PITCHES, ROLES, fileName, folderName, roleLabel, useKitsStore } from "../stores/kits";
import { useMidiStore } from "../stores/midi";
import { DRUM_KEYS } from "../stores/samples";
import { noteName } from "../format";
import type { KitRole } from "../types";

const store = useKitsStore();
const card = useCardStore();
const midi = useMidiStore();
const name = ref("");
const listEl = ref<HTMLElement | null>(null);

const withRole = computed(() => store.pool.filter((f) => f.role).length);
const swapPad = computed(() => (store.swap && store.kit ? store.kit.pads[store.swap.pad] : null));
const lit = (p: number) => store.padDown(p) || midi.notes.has(PAD_PITCHES[p]);
const secs = (p: number) => store.padStates[p]?.secs;

function padTitle(p: number) {
  const rel = store.kit?.pads[p].rel;
  return `${rel ?? "Empty pad"} · key ${keyLabel(DRUM_KEYS[p])} · ${noteName(PAD_PITCHES[p])}`;
}

// The highlighted file of the replace list stays on screen.
watch(
  () => store.swap?.cursor,
  async (rel) => {
    await nextTick();
    if (rel) listEl.value?.querySelector(`[data-rel="${CSS.escape(rel)}"]`)?.scrollIntoView({ block: "nearest" });
  },
);

function onKey(e: KeyboardEvent) {
  const target = e.target as HTMLInputElement | null;
  if (target?.type === "range") return; // the volume slider keeps its keys
  const typing = target?.tagName === "INPUT" || target?.tagName === "SELECT";
  const handled = () => e.preventDefault();
  if (store.swap) {
    switch (e.key) {
      case "ArrowDown":
      case "ArrowUp":
        handled();
        return store.swapMove(e.key === "ArrowDown" ? 1 : -1);
      case "Enter":
        handled();
        return store.keepSwap();
      case "Escape":
        handled();
        return store.cancelSwap();
    }
  }
  if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
  if (store.keyDown(e.code)) return handled();
  if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
    handled();
    void store.select(store.active + (e.key === "ArrowRight" ? 1 : -1));
  }
}
const onKeyUp = (e: KeyboardEvent) => store.keyUp(e.code);
// Key-ups are lost while the window has no focus: every note is released.
const onBlur = () => store.allOff();

onMounted(() => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("keyup", onKeyUp);
  window.addEventListener("blur", onBlur);
  void store.loadPool().then(() => {
    if (store.kits.length) void store.arm();
  });
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("keyup", onKeyUp);
  window.removeEventListener("blur", onBlur);
  store.leave();
});
</script>

<template>
  <div class="flex-1 overflow-auto px-6 py-5">
    <NoCard v-if="!card.root" />
    <div class="flex flex-col gap-4" v-else>
      <div class="panel flex items-center gap-4 flex-wrap">
        <div class="flex gap-1">
          <button :class="{ primary: store.mode === 'drums' }" @click="store.mode = 'drums'" title="Each pad draws a kick, a snare, a hat… found by the files' and folders' names">Drums</button>
          <button :class="{ primary: store.mode === 'chaos' }" @click="store.mode = 'chaos'" title="Each pad draws any one-shot of the card">Chaos</button>
        </div>
        <label class="field">
          Kits
          <select v-model.number="store.count">
            <option v-for="n in KIT_COUNTS" :key="n" :value="n">{{ n }}</option>
          </select>
        </label>
        <label class="inline-flex items-center gap-1.5"><input type="checkbox" v-model="store.user" />Your samples</label>
        <label class="inline-flex items-center gap-1.5"><input type="checkbox" v-model="store.factory" />Factory library</label>
        <button class="primary" :disabled="store.loadingPool || (!store.user && !store.factory)" @click="store.rollAll()">
          <Dices class="icon" />Roll {{ store.count }} kit{{ store.count > 1 ? "s" : "" }}
        </button>
        <span class="text-fg-dim text-[12px] tabular-nums" v-if="store.loadingPool"><LoaderCircle class="icon animate-spin" /> Reading the card…</span>
        <span class="text-fg-dim text-[12px] tabular-nums" v-else-if="store.pool.length">
          {{ store.pool.length.toLocaleString() }} one-shots · {{ withRole.toLocaleString() }} recognised as a drum sound by their name or folder
        </span>
      </div>
      <div class="msg msg-err" v-if="store.poolError">{{ store.poolError }}</div>
      <div class="msg msg-warn" v-else-if="!store.user && !store.factory">Tick at least one of the two: your samples or the factory library.</div>
      <div class="text-fg-dim" v-else-if="!store.kits.length">
        Roll draws {{ store.count }} kit{{ store.count > 1 ? "s" : "" }} of 8 pads from the one-shots of the card (short audio files; loops and the samples
        of multi-samples are left out). <b>Drums</b> gives each pad a sound (kick, snare, hats…) found by the files' and folders' names,
        <b>Chaos</b> takes any one-shot. Nothing is written to the card until you save a kit.
      </div>

      <div class="flex gap-5 items-start" v-if="store.kits.length">
        <!-- The kits drawn: click or ← / → to play another one. -->
        <div class="flex flex-col gap-1.5 w-64 shrink-0">
          <div
            v-for="(k, i) in store.kits"
            :key="k.id"
            class="panel p-2 cursor-pointer flex flex-col gap-1"
            :class="i === store.active ? 'border-accent' : 'hover:border-fg-dim'"
            @click="store.select(i)"
          >
            <div class="flex items-center gap-2">
              <span class="font-semibold" :class="{ 'text-accent': i === store.active }">Kit {{ i + 1 }}</span>
              <button class="ml-auto px-1.5 py-0.5" title="Draw this kit again (locked pads kept)" @click.stop="store.rollKit(i)"><Dice5 class="icon" /></button>
            </div>
            <div class="text-[11px] text-fg-dim leading-tight truncate" v-for="(p, pi) in k.pads" :key="pi" :title="p.rel ?? ''">
              {{ pi + 1 }} · {{ p.rel ? fileName(p.rel) : "—" }}
            </div>
          </div>
          <div class="text-fg-dim text-[12px]">← / → play the previous / next kit</div>
        </div>

        <div class="flex flex-col gap-4 min-w-0 flex-1" v-if="store.kit">
          <div class="panel flex flex-col gap-3">
            <div class="flex items-center gap-2.5">
              <span class="font-semibold">Kit {{ store.active + 1 }}</span>
              <LoaderCircle class="icon animate-spin text-fg-dim" v-if="store.arming" />
              <button class="ml-auto" @click="store.rollKit(store.active)"><Dice5 class="icon" />Draw again</button>
            </div>
            <div class="msg msg-err" v-if="store.armError">{{ store.armError }}</div>
            <div class="grid grid-cols-4 gap-2">
              <div
                v-for="(pad, p) in store.kit.pads"
                :key="p"
                class="rounded border flex flex-col gap-1 p-2 min-w-0 select-none"
                :class="[lit(p) ? 'bg-accent text-on-accent border-accent' : 'bg-bg-3', store.swap?.pad === p ? 'border-accent' : 'border-line']"
              >
                <div class="flex items-center gap-1 text-[11px]" :class="lit(p) ? '' : 'text-fg-dim'">
                  <span class="font-semibold">{{ keyLabel(DRUM_KEYS[p]) }}</span>
                  <span>· {{ noteName(PAD_PITCHES[p]) }}</span>
                  <span class="ml-auto tabular-nums" v-if="secs(p) != null">{{ secs(p)!.toFixed(2) }} s</span>
                </div>
                <select
                  v-if="store.mode === 'drums' && pad.role"
                  class="text-[12px] py-0.5"
                  :value="pad.role"
                  title="What this pad draws"
                  @change="store.setRole(p, ($event.target as HTMLSelectElement).value as KitRole)"
                >
                  <option v-for="r in ROLES" :key="r.id" :value="r.id">{{ r.label }} ({{ (store.byRole.get(r.id)?.length ?? 0).toLocaleString() }})</option>
                </select>
                <span v-else class="text-[12px]" :class="lit(p) ? '' : 'text-fg-dim'">{{ pad.rel ? roleLabel(store.roleOf.get(pad.rel) ?? null) : "" }}</span>
                <!-- The pad itself: pressed to play. -->
                <div
                  class="cursor-pointer min-h-12 flex flex-col justify-center"
                  :title="padTitle(p)"
                  @pointerdown.prevent="store.keyDown(DRUM_KEYS[p])"
                  @pointerup="store.keyUp(DRUM_KEYS[p])"
                  @pointerleave="store.keyUp(DRUM_KEYS[p])"
                >
                  <template v-if="pad.rel">
                    <span class="font-semibold truncate">{{ fileName(pad.rel) }}</span>
                    <span class="text-[11px] truncate" :class="lit(p) ? '' : 'text-fg-dim'">{{ folderName(pad.rel) }}</span>
                  </template>
                  <span v-else class="text-fg-dim">Empty</span>
                  <span class="text-[11px] text-bad truncate" v-if="store.padStates[p]?.error" :title="store.padStates[p]!.error!">Cannot be read</span>
                </div>
                <div class="flex gap-1">
                  <button class="px-1.5 py-0.5" title="Draw this pad again" @click="store.rollPad(p)"><Dice5 class="icon" /></button>
                  <button class="px-1.5 py-0.5" :class="{ primary: pad.locked }" :title="pad.locked ? 'Locked: kept by Roll. Click to unlock' : 'Lock: keep this sample when rolling'" @click="store.toggleLock(p)">
                    <Lock class="icon" v-if="pad.locked" /><LockOpen class="icon" v-else />
                  </button>
                  <button class="px-1.5 py-0.5" :class="{ primary: store.swap?.pad === p }" title="Replace: pick another sample, heard at once" @click="store.startSwap(p)"><Replace class="icon" /></button>
                </div>
              </div>
            </div>
            <div class="text-fg-dim text-[12px]">
              Keys {{ keyLabel(DRUM_KEYS[0]) }} to {{ keyLabel(DRUM_KEYS[DRUM_KEYS.length - 1]) }} play pads 1 to 8, or click a pad<template v-if="midi.current">, or C4 to C5 on the MIDI keyboard</template>. Only the samples are heard: the Subtracks machine's settings on the device are left out.
            </div>
          </div>

          <!-- Replacing a pad: every file highlighted is on the pad at once. -->
          <div class="panel flex flex-col gap-2.5" v-if="store.swap && swapPad">
            <div class="flex items-center gap-2.5 flex-wrap">
              <span class="font-semibold">Replace pad {{ store.swap.pad + 1 }}</span>
              <div class="flex gap-1" v-if="swapPad.role">
                <button :class="{ primary: !store.swap.all }" @click="store.swap.all = false">{{ roleLabel(swapPad.role) }} only</button>
                <button :class="{ primary: store.swap.all }" @click="store.swap.all = true">All one-shots</button>
              </div>
              <div class="ml-auto flex gap-1.5">
                <button class="primary" @click="store.keepSwap()"><Check class="icon" />Keep</button>
                <button @click="store.cancelSwap()"><X class="icon" />Cancel</button>
              </div>
            </div>
            <div class="relative">
              <Search class="icon absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-dim" />
              <input v-model="store.swap.query" class="w-full pl-8" placeholder="Search by name or folder" />
            </div>
            <div class="list-box max-h-80 overflow-auto" ref="listEl">
              <div
                v-for="f in store.swapList"
                :key="f.rel"
                :data-rel="f.rel"
                class="flex gap-2 px-2 py-0.5 cursor-pointer min-w-0"
                :class="f.rel === store.swap.cursor ? 'bg-accent text-on-accent' : 'hover:bg-bg-3'"
                @click="store.swapTo(f.rel)"
                @dblclick="store.keepSwap()"
              >
                <span class="truncate shrink-0 max-w-[50%]">{{ fileName(f.rel) }}</span>
                <span class="truncate text-[12px] self-center" :class="f.rel === store.swap.cursor ? '' : 'text-fg-dim'" :title="f.rel">{{ f.rel }}</span>
              </div>
              <div class="px-2 py-1 text-fg-dim" v-if="!store.swapList.length">No file matches.</div>
            </div>
            <div class="text-fg-dim text-[12px]">
              ↑ / ↓ put the next file on the pad at once: play it to hear it. Enter or a double click keeps it, Esc puts back the one before.
              <template v-if="store.swapList.length >= 500"> The first 500 files are shown: type to narrow down.</template>
            </div>
          </div>

          <div class="panel flex flex-col gap-2.5">
            <div class="flex items-center gap-2.5 flex-wrap">
              <label class="field">Name <input v-model="name" placeholder="My kit" /></label>
              <button class="primary" :disabled="!name.trim() || store.saving || card.readOnly" @click="store.save(name)">
                <LoaderCircle class="icon animate-spin" v-if="store.saving" /><Save class="icon" v-else />Save to the card
              </button>
              <span class="text-warn text-[12px]" v-if="card.readOnly">The card is write-protected</span>
            </div>
            <div class="text-fg-dim text-[12px]">
              Writes the kit as a drum set in User/Drum Sets/&lt;name&gt;/, with a copy of its samples, so it stays whole if the originals move.
            </div>
            <div class="msg msg-ok" v-if="store.saved">Saved: {{ store.saved.rel }} ({{ store.saved.samples }} sample{{ store.saved.samples > 1 ? "s" : "" }})</div>
            <div class="msg msg-err" v-if="store.saveError">{{ store.saveError }}</div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
