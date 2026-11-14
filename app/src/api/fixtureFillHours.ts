import type { FillHoursBatchChange } from "../bindings/FillHoursBatchChange";
import type { FillHoursRefusal } from "../bindings/FillHoursRefusal";
import type { FillHoursView } from "../bindings/FillHoursView";
import type { MothApi } from "./MothApi";

type Host = Pick<MothApi, "getLibraryView">;

/**
 * The fill-hours half of the dev fixture. The view is the one `moth_core::fill_hours` generated
 * (fixtures/fill_hours/view.json, written by moth-core's tests). Saving or dismissing removes the
 * games; undoing a save brings them back. Only imported behind `import.meta.env.DEV`.
 */

const files = import.meta.glob<FillHoursView>("./fixtures/fill_hours/view.json", { eager: true, import: "default" });

const MAX_BATCH = 2000;

export function fillHoursFixture(host: Host): { api: Pick<MothApi, "getFillHours" | "answerFillHoursBatch" | "dismissFillHours">; owns: (token: string) => boolean; undo: (token: string) => Promise<void> } {
  let view = structuredClone(files["./fixtures/fill_hours/view.json"] as FillHoursView);
  const undos = new Map<string, FillHoursView>();
  let next = 0;
  return {
    owns: (token) => undos.has(token),
    undo: (token) => {
      const before = undos.get(token);
      if (!before) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      undos.delete(token);
      view = before;
      return Promise.resolve();
    },
    api: {
      getFillHours: (appid) => Promise.resolve({ prompts: structuredClone(view.prompts.filter((p) => appid === undefined || p.appid === appid)) }),
      answerFillHoursBatch: async (entries): Promise<FillHoursBatchChange> => {
        if (entries.length === 0) throw new Error("There are no hours to save.");
        if (entries.length > MAX_BATCH) throw new Error(`Too many games at once (at most ${MAX_BATCH}).`);
        const refused: FillHoursRefusal[] = [];
        const done: string[] = [];
        for (const e of entries) {
          const prompt = view.prompts.find((p) => p.appid === e.appid);
          if (!Number.isFinite(e.hours) || e.hours <= 0 || e.hours > 10000) refused.push({ appid: e.appid, message: "hours must be more than 0 and at most 10000" });
          else if (!prompt) refused.push({ appid: e.appid, message: "That question is already answered." });
          else if (done.includes(e.appid)) refused.push({ appid: e.appid, message: "That game is listed twice." });
          else done.push(e.appid);
        }
        if (done.length === 0) return { change: null, refused };
        const token = `fixture-fill-${next++}`;
        undos.set(token, view);
        const first = view.prompts.find((p) => p.appid === done[0])!;
        const hours = entries.find((e) => e.appid === done[0])!.hours;
        view = { prompts: view.prompts.filter((p) => !done.includes(p.appid)) };
        const toast = done.length === 1 ? `${hours}h added to ${first.name}, as hours from before Moth.` : `Added hours to ${done.length} games.`;
        return { change: { library: await host.getLibraryView(), card: null, toast, undo: token }, refused };
      },
      dismissFillHours: (appid) => {
        view = { prompts: view.prompts.filter((p) => p.appid !== appid) };
        return Promise.resolve();
      },
    },
  };
}
