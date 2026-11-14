import { describe, expect, it } from "vitest";
import { promptList, type PromptEntry } from "./promptRegistry";
import { promptsFor } from "./prompts";

const undo = { prompt: { button: "view", label: "Undo" } as const, overLayers: true };
const text = (list: ReadonlyArray<{ button: string; label: string }>) => list.map((q) => `${q.button}:${q.label}`);

describe("promptList", () => {
  it("an Undo patch on a six-button Tonight bar drops the lowest-value button instead of making seven", () => {
    const prompts = promptsFor("tonight", { slot: "pick", part: "play", queued: true });
    expect(prompts).toHaveLength(6);
    const entry: PromptEntry = { prompts, rank: 0, patches: [undo] };
    const list = text(promptList(entry, null));
    expect(list).toHaveLength(6);
    expect(list).toContain("view:Undo");
    expect(list).toContain("x:Remove from Up next");
    expect(list).not.toContain("rb:Library");
  });

  it("a short bar just gains the patch", () => {
    const prompts = promptsFor("tonight", { slot: "up" });
    const list = text(promptList({ prompts, rank: 0, patches: [undo] }, null));
    expect(list).toEqual(["a:Play", "x:Move or remove", "y:Log missed time", "rb:Library", "view:Undo"]);
  });

  it("a bar that was already past six (Library) is left alone", () => {
    const prompts = promptsFor("library");
    expect(promptList({ prompts, rank: 0, patches: [undo] }, null)).toHaveLength(prompts.length);
  });
});
