<script setup lang="ts">
/** Edit's Save: a new .elmulti next to the one opened ("<name> LOOP" by default, the original kept), or the one
 *  opened overwritten. */
import { CopyPlus, FileWarning, LoaderCircle, TriangleAlert, X } from "lucide-vue-next";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { useEditStore } from "../stores/edit";

const emit = defineEmits<{ (e: "close"): void }>();
const store = useEditStore();

const fileName = computed(() => store.path?.split(/[\\/]/).pop() ?? "");
const folder = computed(() => store.path?.slice(0, Math.max(0, store.path.length - fileName.value.length - 1)) ?? "");
const stem = computed(() => fileName.value.replace(/\.elmulti$/i, ""));
const name = ref(`${stem.value} LOOP`);
const busy = ref<"new" | "overwrite" | null>(null);
const error = ref<string | null>(null);
const input = ref<HTMLInputElement | null>(null);
/** The second modal, asking whether to really overwrite the file opened. */
const confirming = ref(false);

async function saveNew() {
  if (busy.value || !name.value.trim()) return;
  busy.value = "new";
  error.value = null;
  try {
    await store.saveAs(name.value);
    emit("close");
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = null;
  }
}
async function overwrite() {
  if (busy.value) return;
  confirming.value = false;
  busy.value = "overwrite";
  error.value = null;
  await store.save();
  busy.value = null;
  if (store.error) error.value = store.error;
  else emit("close");
}

const onKey = (e: KeyboardEvent) => {
  if (e.key !== "Escape") return;
  if (confirming.value) confirming.value = false;
  else emit("close");
};
onMounted(async () => {
  window.addEventListener("keydown", onKey);
  await nextTick();
  input.value?.focus();
  input.value?.select();
});
/** Cancel takes the focus, so Enter does not overwrite by accident. */
const cancelBtn = ref<HTMLButtonElement | null>(null);
watch(confirming, async (open) => {
  if (!open) return;
  await nextTick();
  cancelBtn.value?.focus();
});
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div class="fixed inset-0 bg-[rgb(0_0_0/.55)] flex items-center justify-center z-50" @click.self="emit('close')">
    <div class="w-[560px] max-w-[calc(100vw-40px)] bg-bg-2 border border-line rounded-[10px] px-[22px] py-5 flex flex-col gap-4" role="dialog" aria-label="Save the multi-sample">
      <div class="flex items-center justify-between">
        <h2 class="m-0 text-xl tracking-[.04em]">Save the multi-sample</h2>
        <button class="bg-transparent border-none text-fg-dim hover:bg-transparent hover:text-fg" @click="emit('close')" aria-label="Close"><X class="icon" /></button>
      </div>

      <div class="flex flex-col gap-2 border border-line rounded-lg p-3">
        <div class="font-semibold flex items-center gap-2"><CopyPlus class="icon text-accent" />As a new multi-sample</div>
        <div class="flex items-center gap-1.5">
          <input ref="input" type="text" class="flex-1" v-model="name" @keydown.enter.prevent="saveNew" aria-label="New multi-sample name" />
          <span class="text-fg-dim">.elmulti</span>
        </div>
        <div class="text-fg-dim text-[12px] break-all">
          In the same folder ({{ folder }}), sharing the same samples: nothing is copied. {{ fileName }} stays as it is,
          and the editor goes on with the new one.
        </div>
        <div>
          <button class="primary" :disabled="!!busy || !name.trim()" @click="saveNew">
            <LoaderCircle v-if="busy === 'new'" class="icon animate-spin" />Save as {{ name.trim() || "…" }}.elmulti
          </button>
        </div>
      </div>

      <div class="flex flex-col gap-2 border border-line rounded-lg p-3">
        <div class="font-semibold flex items-center gap-2"><FileWarning class="icon text-warn" />Overwrite {{ fileName }}</div>
        <div class="text-fg-dim text-[12px]">
          The loops, velocity layer thresholds and name it held are replaced. The samples are not touched. Projects on the
          Tonverk that loaded it keep their own copy until it is loaded again on the track.
        </div>
        <div>
          <button :disabled="!!busy" @click="confirming = true">
            <LoaderCircle v-if="busy === 'overwrite'" class="icon animate-spin" />Overwrite {{ fileName }}
          </button>
        </div>
      </div>

      <div class="msg msg-err" v-if="error">{{ error }}</div>
    </div>

    <div v-if="confirming" class="fixed inset-0 bg-[rgb(0_0_0/.45)] flex items-center justify-center z-[60]" @click.self="confirming = false">
      <div class="w-[460px] max-w-[calc(100vw-40px)] bg-bg-2 border border-warn rounded-[10px] px-[22px] py-5 flex flex-col gap-3" role="alertdialog" aria-label="Overwrite the original">
        <h2 class="m-0 text-lg flex items-center gap-2 text-warn"><TriangleAlert class="w-5 h-5" />Overwrite {{ fileName }}?</h2>
        <p class="m-0 leading-normal">
          The original multi-sample is replaced by the one on screen. Its previous loops, velocity layer thresholds and
          name cannot be brought back.
        </p>
        <div class="flex justify-end gap-2">
          <button ref="cancelBtn" @click="confirming = false">Cancel</button>
          <button class="primary" @click="overwrite">Overwrite</button>
        </div>
      </div>
    </div>
  </div>
</template>
