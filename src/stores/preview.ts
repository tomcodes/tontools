import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import type { ElmultiEntry, PreviewResult, PreviewSequence, RenderProgress, TemplateInfo } from "../types";
import { cardPath, isUnder, useCardStore } from "./card";

export const usePreviewStore = defineStore("preview", () => {
  const card = useCardStore();
  /** The card's Multi-sampled Instruments folder, listed by default. */
  const cardFolder = computed(() => (card.root ? cardPath(card.root, "User", "Multi-sampled Instruments") : null));
  const folder = ref<string | null>(null);
  /** The list follows the app's card until another folder is chosen by hand. */
  const followsCard = ref(true);
  const multis = ref<ElmultiEntry[]>([]);
  const templates = ref<TemplateInfo[]>([]);
  const selected = ref<string | null>(null);
  const template = ref("keys");
  const bpm = ref(120);
  const releaseSecs = ref(0.4);
  /** Repeat the rendered sequence until Stop. */
  const looped = ref(false);
  const result = ref<PreviewResult | null>(null);
  const rendering = ref(false);
  const error = ref<string | null>(null);
  const filter = ref("");
  const progress = ref<RenderProgress | null>(null);
  /** The notes the current template plays for the selected multi-sample, shown before rendering. */
  const sequence = ref<PreviewSequence | null>(null);
  let listening = false;

  async function refreshSequence() {
    try {
      sequence.value = await api.previewSequence(template.value, selected.value);
    } catch {
      sequence.value = null;
    }
  }
  watch([template, selected], refreshSequence, { immediate: true });

  const percent = computed(() => {
    const p = progress.value;
    if (!p || p.total === 0) return 0;
    return Math.min(100, Math.round((p.done / p.total) * 100));
  });

  async function ensureListeners() {
    if (listening) return;
    listening = true;
    await api.onPreviewProgress((p) => {
      progress.value = p;
    });
    await api.onPreviewDone((d) => {
      rendering.value = false;
      progress.value = null;
      // The render thread starts playback when it is done: stopped meanwhile (Stop, or the view was left), silence it.
      if (!playing.value) api.stopPlayback();
      if (d.kind === "finished") result.value = d;
      else {
        result.value = null;
        error.value = d.message;
      }
    });
  }

  const visibleMultis = computed(() => {
    const q = filter.value.trim().toLowerCase();
    return q ? multis.value.filter((m) => m.name.toLowerCase().includes(q)) : multis.value;
  });
  const selectedEntry = computed(() => multis.value.find((m) => m.path === selected.value) ?? null);
  const missingSlots = computed(() => result.value?.info.slots.filter((s) => s.error) ?? []);

  async function init() {
    await ensureListeners();
    if (!templates.value.length) templates.value = await api.listPreviewTemplates().catch(() => []);
    await card.init();
    if (followsCard.value && cardFolder.value && folder.value !== cardFolder.value) await setFolder(cardFolder.value);
  }

  watch(cardFolder, (f) => {
    if (followsCard.value && f && f !== folder.value) void setFolder(f);
  });

  /** The folder changed on disk: its multi-samples are listed again (the one picked stays picked). */
  watch(
    () => card.indexChanged,
    (ch) => {
      if (ch && folder.value && isUnder(folder.value, ch.root)) void setFolder(folder.value);
    },
  );

  async function setFolder(dir: string) {
    followsCard.value = dir === cardFolder.value;
    folder.value = dir;
    error.value = null;
    try {
      multis.value = await api.listElmultis(dir);
    } catch (e) {
      multis.value = [];
      error.value = String(e);
    }
  }

  /** Opens one .elmulti picked by hand: listed on its own. */
  function openFile(path: string) {
    const name = path.split(/[\\/]/).pop()?.replace(/\.elmulti$/i, "") ?? path;
    if (!multis.value.some((m) => m.path === path)) multis.value = [{ name, path, key_zones: 0 }, ...multis.value];
    selected.value = path;
    result.value = null;
  }

  /** True between a render/play and Stop, so a switch of multi-sample or sequence follows the playback. */
  const playing = ref(false);
  /** Playback position in seconds inside the last render, polled while playing; null when silent. */
  const position = ref<number | null>(null);
  let poll: ReturnType<typeof setInterval> | null = null;

  function startPolling() {
    if (poll) return;
    poll = setInterval(async () => {
      try {
        const p = await api.playbackPosition();
        position.value = p;
        // The playback ran out (not looped): stop following it. A render or a seek in flight has
        // no position yet, so those are left alone.
        if (p === null && !rendering.value && !seeking) {
          playing.value = false;
          stopPolling();
        }
      } catch {
        position.value = null;
      }
    }, 100);
  }

  function stopPolling() {
    if (poll) clearInterval(poll);
    poll = null;
    position.value = null;
  }
  watch(playing, (p) => (p ? startPolling() : stopPolling()));

  /** Selecting while playing re-renders (or fetches from cache) and resumes at the same position. */
  async function select(path: string) {
    selected.value = path;
    result.value = null;
    if (playing.value) await play(true);
  }

  async function setTemplate(id: string) {
    template.value = id;
    if (playing.value) await play(true);
  }

  async function play(continuePlayback = false) {
    if (!selected.value || rendering.value) return;
    await ensureListeners();
    rendering.value = true;
    playing.value = true;
    error.value = null;
    progress.value = null;
    try {
      await api.startPreview(selected.value, template.value, bpm.value, releaseSecs.value, looped.value, continuePlayback);
    } catch (e) {
      rendering.value = false;
      result.value = null;
      error.value = String(e);
    }
  }

  async function replay() {
    try {
      playing.value = true;
      await api.replayPreview(looped.value);
    } catch (e) {
      error.value = String(e);
    }
  }

  let seeking = false;

  /** Moves the playhead: restarts the last render at `secs`, starting playback if needed. */
  async function seek(secs: number) {
    if (!result.value) return;
    seeking = true;
    try {
      await api.seekPreview(looped.value, secs);
      position.value = secs;
      playing.value = true;
    } catch (e) {
      error.value = String(e);
    } finally {
      seeking = false;
    }
  }

  function stop() {
    playing.value = false;
    api.stopPlayback();
  }

  async function exportWav(path: string) {
    try {
      await api.exportPreview(path);
    } catch (e) {
      error.value = String(e);
    }
  }

  return { cardFolder, followsCard, folder, multis, templates, selected, template, bpm, releaseSecs, looped, result, rendering, playing, position, error, filter, progress, percent, sequence, visibleMultis, selectedEntry, missingSlots, init, setFolder, openFile, select, setTemplate, play, replay, seek, stop, exportWav };
});
