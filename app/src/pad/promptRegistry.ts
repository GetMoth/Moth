import { promptSignature, promptsFor, screenForLayer, type Prompt } from "./prompts";

export type PromptPatch = { prompt: Prompt; overLayers: boolean };
export type PromptEntry = { prompts: ReadonlyArray<Prompt>; rank: number; patches?: ReadonlyArray<PromptPatch> };

/** Pages register at rank 0; a layer that brings its own list registers at `LAYER_RANK` or above. The highest rank wins, the newest registration breaks a tie. */
export const LAYER_RANK = 10;

export class PromptRegistry {
  private entries = new Map<string, PromptEntry & { seq: number; sig: string }>();
  private seq = 0;
  private top: PromptEntry | null = null;
  private patches = new Map<string, PromptPatch>();
  private listeners = new Set<() => void>();

  set = (key: string, prompts: ReadonlyArray<Prompt>, rank = 0) => {
    const sig = promptSignature(prompts);
    const old = this.entries.get(key);
    if (old && old.sig === sig && old.rank === rank) return;
    this.entries.set(key, { prompts, rank, sig, seq: ++this.seq });
    this.refresh();
  };

  delete = (key: string) => {
    if (this.entries.delete(key)) this.refresh();
  };

  patch = (key: string, prompt: Prompt | null, overLayers = false) => {
    const old = this.patches.get(key);
    if (!prompt) {
      if (this.patches.delete(key)) this.refresh();
      return;
    }
    if (old && old.prompt.button === prompt.button && old.prompt.label === prompt.label && old.overLayers === overLayers) return;
    this.patches.set(key, { prompt, overLayers });
    this.refresh();
  };

  snapshot = (): PromptEntry | null => this.top;

  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  };

  private refresh() {
    let best: (PromptEntry & { seq: number }) | null = null;
    for (const e of this.entries.values()) if (!best || e.rank > best.rank || (e.rank === best.rank && e.seq > best.seq)) best = e;
    const patches = [...this.patches.values()];
    this.top = best ? { prompts: best.prompts, rank: best.rank, patches } : patches.length ? { prompts: [], rank: -1, patches } : null;
    this.listeners.forEach((fn) => fn());
  }
}

export const MAX_PROMPTS = 6;
const DROP_FIRST: ReadonlyArray<Prompt["button"]> = ["rb", "lb", "y", "rt", "lt"];

export function promptList(entry: PromptEntry | null, topLayer: string | null): ReadonlyArray<Prompt> {
  const own = entry && entry.rank >= LAYER_RANK ? entry.prompts : null;
  const base = own ?? (topLayer ? promptsFor(screenForLayer(topLayer)) : (entry?.prompts ?? []));
  const patches = (entry?.patches ?? []).filter((x) => x.overLayers || !topLayer);
  const merged = patches.reduce<ReadonlyArray<Prompt>>((list, { prompt }) => (list.some((q) => q.button === prompt.button) ? list.map((q) => (q.button === prompt.button ? prompt : q)) : [...list, prompt]), base);
  return base.length <= MAX_PROMPTS ? fit(merged, patches.map((x) => x.prompt.button)) : merged;
}

/** A patch (Undo) that pushes a bar of six or fewer over six takes the lowest-value base buttons' place, never the patch's own. */
function fit(list: ReadonlyArray<Prompt>, patched: ReadonlyArray<Prompt["button"]>): ReadonlyArray<Prompt> {
  let out = list;
  for (const button of DROP_FIRST) {
    if (out.length <= MAX_PROMPTS) break;
    if (!patched.includes(button)) out = out.filter((q) => q.button !== button);
  }
  return out;
}
