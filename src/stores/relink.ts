import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../api";
import type { MissingFile, ProjectRepair, Relink, RelinkPlan } from "../types";
import { useCardStore } from "./card";
import { screen } from "../nav";

/** One project's outcome after a repair. */
export interface RelinkResult {
  project: string;
  ok: boolean;
  text: string;
}

const keyOf = (p: ProjectRepair, m: MissingFile) => `${p.dir}\n${m.wavetable ? "w" : "s"}\n${m.id}`;

/** Relink Missing Files: the missing samples of every project, the file picked for each, the repair. */
export const useRelinkStore = defineStore("relink", () => {
  const cardStore = useCardStore();
  const card = computed(() => cardStore.root);
  const plan = shallowRef<RelinkPlan | null>(null);
  const loading = ref(false);
  const applying = ref(false);
  const error = ref<string | null>(null);
  const results = ref<RelinkResult[]>([]);
  /** Chosen file per missing entry (card-relative), or null to leave it as it is. */
  const choices = ref(new Map<string, string | null>());

  const choice = (p: ProjectRepair, m: MissingFile) => choices.value.get(keyOf(p, m)) ?? null;
  function choose(p: ProjectRepair, m: MissingFile, path: string | null) {
    const next = new Map(choices.value);
    next.set(keyOf(p, m), path);
    choices.value = next;
  }

  const repairable = computed(() => (plan.value?.projects ?? []).filter((p) => !p.blocked));
  /** The changes to write, per project. */
  const pending = computed(() =>
    repairable.value
      .map((p) => ({
        project: p,
        changes: p.missing.flatMap((m): Relink[] => {
          const path = choice(p, m);
          return path ? [{ wavetable: m.wavetable, id: m.id, path }] : [];
        }),
      }))
      .filter((x) => x.changes.length > 0),
  );
  const pendingCount = computed(() => pending.value.reduce((n, x) => n + x.changes.length, 0));

  /** Called each time the tool opens: the card is read again, it may have changed since (a project saved
   * on the Tonverk, a sample deleted). */
  async function detect() {
    await cardStore.init();
    await load();
  }

  watch(card, () => {
    plan.value = null;
    results.value = [];
    error.value = null;
    void load();
  });

  /** The card changed on disk (a sample moved back, a project saved): the plan is read again while the tool
   * is on screen (choices made kept), not while it writes. */
  watch(
    () => cardStore.indexChanged,
    (ch) => {
      if (ch && ch.root === card.value && screen.value === "relink" && !applying.value) void load();
    },
  );

  /** `fresh`: walk the card again for the same-name files (Refresh); the projects are always read again. */
  async function load(fresh = false) {
    const root = card.value;
    if (!root || loading.value) return;
    loading.value = true;
    error.value = null;
    try {
      const p = await api.relinkPlan(root, fresh);
      if (card.value !== root) return;
      // Each missing file starts on its likeliest same-name file (none: left as it is).
      // A choice already made stays (a reload after a change on disk).
      const next = new Map<string, string | null>();
      for (const proj of p.projects)
        for (const m of proj.missing) {
          const key = keyOf(proj, m);
          next.set(key, choices.value.has(key) ? choices.value.get(key)! : (m.candidates[0] ?? null));
        }
      choices.value = next;
      plan.value = p;
    } catch (e) {
      plan.value = null;
      error.value = String(e);
    } finally {
      loading.value = false;
    }
    void cardStore.refreshReadOnly();
  }

  /** Writes the chosen paths, one project at a time; a failure stops nothing else. */
  async function apply() {
    if (applying.value || !pendingCount.value) return;
    applying.value = true;
    error.value = null;
    const out: RelinkResult[] = [];
    for (const { project, changes } of pending.value) {
      try {
        await api.relinkProject(project.dir, changes);
        out.push({ project: project.name, ok: true, text: `${changes.length} file(s) relinked.` });
      } catch (e) {
        out.push({ project: project.name, ok: false, text: String(e) });
      }
    }
    applying.value = false;
    await load();
    results.value = out;
  }

  return { card, plan, loading, applying, error, results, choice, choose, repairable, pending, pendingCount, detect, load, apply };
});
