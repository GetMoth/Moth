import { act, render } from "@testing-library/react";
import { useRef } from "react";
import { describe, expect, it, vi } from "vitest";
import { DisplayContext } from "../shell/display";
import { ShellContext, type ShellApi } from "../shell/context";
import type { PadAction } from "../shell/keymap";
import { usePanelArrange } from "./usePanelArrange";

function harness() {
  const binds = new Map<PadAction, (() => boolean | void)[]>();
  const shell = {
    padBinds: {
      register: (a: PadAction, h: () => boolean | void) => {
        binds.set(a, [h, ...(binds.get(a) ?? [])]);
        return () => binds.set(a, (binds.get(a) ?? []).filter((x) => x !== h));
      },
      has: (a: PadAction) => !!binds.get(a)?.length,
    },
    tvTabs: { register: () => () => {} },
    keyCtx: () => ({ layerOpen: false }),
  } as unknown as ShellApi;
  const press = (a: PadAction) => act(() => void binds.get(a)?.find((h) => h() !== false));
  return { shell, press };
}

function Grid({ dir, move }: { dir: "ltr" | "rtl"; move: (id: string, to: number) => void }) {
  const root = useRef<HTMLDivElement>(null);
  usePanelArrange({ root, enabled: true, shown: () => ["a", "b", "c"], move, snapshot: () => () => {}, reset: () => {} });
  return (
    <div ref={root} dir={dir}>
      {["a", "b", "c"].map((id) => (
        <section key={id} data-panel={id}>
          <button>{id}</button>
        </section>
      ))}
    </div>
  );
}

describe("usePanelArrange", () => {
  for (const [dir, left, right] of [
    ["ltr", 0, 2],
    ["rtl", 2, 0],
  ] as const) {
    it(`in ${dir} the D-pad moves a held panel the way it points`, () => {
      const move = vi.fn();
      const { shell, press } = harness();
      const { getByText } = render(
        <ShellContext.Provider value={shell}>
          <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv: true, deck: false }}>
            <Grid dir={dir} move={move} />
          </DisplayContext.Provider>
        </ShellContext.Provider>,
      );
      getByText("b").focus();
      press("pad-x");
      press("pad-left");
      expect(move).toHaveBeenLastCalledWith("b", left);
      press("pad-right");
      expect(move).toHaveBeenLastCalledWith("b", right);
    });
  }
});
