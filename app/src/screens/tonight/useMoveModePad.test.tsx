import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it } from "vitest";
import type { UpNextItem } from "../../bindings/UpNextItem";
import { DisplayContext } from "../../shell/display";
import { ShellContext, type ShellApi } from "../../shell/context";
import type { PadAction } from "../../shell/keymap";
import { useMoveMode } from "./useMoveMode";

const items = ["a", "b", "c"].map((appid, i) => ({ appid, position: i + 1, name: appid }) as UpNextItem);

function mount() {
  const binds = new Map<PadAction, () => boolean | void>();
  const shell = {
    padBinds: { register: (a: PadAction, h: () => boolean | void) => (binds.set(a, h), () => binds.delete(a)), has: (a: PadAction) => binds.has(a) },
    keyCtx: () => ({ layerOpen: false }),
  } as unknown as ShellApi;
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ShellContext.Provider value={shell}>
      <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv: true, deck: false }}>{children}</DisplayContext.Provider>
    </ShellContext.Provider>
  );
  const hook = renderHook(() => useMoveMode(items, () => Promise.resolve()), { wrapper });
  const press = (a: PadAction) => act(() => void binds.get(a)?.());
  const order = () => hook.result.current.items.map((i) => i.appid);
  return { hook, press, order };
}

afterEach(() => {
  document.documentElement.dir = "";
});

describe("Move mode on the D-pad", () => {
  it("left carries the cover earlier in a left-to-right layout", () => {
    const { hook, press, order } = mount();
    act(() => hook.result.current.start("b"));
    press("pad-left");
    expect(order()).toEqual(["b", "a", "c"]);
  });

  it("left carries the cover later in a right-to-left layout, where the row runs the other way", () => {
    document.documentElement.dir = "rtl";
    const { hook, press, order } = mount();
    act(() => hook.result.current.start("b"));
    press("pad-left");
    expect(order()).toEqual(["a", "c", "b"]);
    press("pad-right");
    expect(order()).toEqual(["a", "b", "c"]);
  });
});
