import { describe, expect, it } from "vitest";
import { BUTTON_INDEX, createPadState, STICK, TIMING, type PadButton, type PadEvent, type PadSnapshot } from "./padState";

const INDEX = Object.fromEntries(Object.entries(BUTTON_INDEX).map(([i, b]) => [b, Number(i)])) as Record<PadButton, number>;

function snap(down: PadButton[] = [], axes: number[] = [0, 0, 0, 0], over: Partial<PadSnapshot> = {}): PadSnapshot {
  const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
  for (const b of down) buttons[INDEX[b]] = { pressed: true, value: 1 };
  return { index: 0, id: "Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)", mapping: "standard", buttons, axes, ...over };
}

const kinds = (events: PadEvent[]) => events.filter((e) => e.type === "button").map((e) => `${e.button}:${e.kind}`);

/** Holds `down` from `from` to `to` ms in 16 ms frames and returns everything emitted. */
function run(state: ReturnType<typeof createPadState>, down: PadButton[], from: number, to: number, axes?: number[]) {
  const out: PadEvent[] = [];
  for (let t = from; t <= to; t += 16) out.push(...state.update([snap(down, axes)], t));
  return out;
}

describe("buttons", () => {
  it("maps the standard indices and emits press then release", () => {
    for (const [i, name] of Object.entries(BUTTON_INDEX)) {
      const s = createPadState();
      s.update([snap([])], 0);
      const buttons = Array.from({ length: 17 }, (_, k) => ({ pressed: k === Number(i), value: 0 }));
      const events = s.update([{ ...snap(), buttons }], 16);
      expect(kinds(events)).toEqual(name === "x" || name === "view" ? [] : [`${name}:press`]);
    }
  });

  it("ignores pads without the standard mapping", () => {
    const s = createPadState();
    s.update([snap([], undefined, { mapping: "" })], 0);
    expect(s.update([snap(["a"], undefined, { mapping: "" })], 16)).toEqual([]);
  });

  it("treats an analogue trigger past half as pressed", () => {
    const s = createPadState();
    s.update([snap()], 0);
    const buttons = Array.from({ length: 17 }, (_, k) => ({ pressed: false, value: k === 7 ? 0.7 : 0 }));
    expect(kinds(s.update([{ ...snap(), buttons }], 16))).toEqual(["rt:press"]);
  });

  it.each(["a", "b", "y", "lb", "rb", "menu"] as PadButton[])("%s never repeats", (b) => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(kinds(run(s, [b], 16, 3000))).toEqual([`${b}:press`]);
    expect(kinds(run(s, [], 3016, 3032))).toEqual([`${b}:release`]);
  });

  it("repeats LT and RT every 250 ms", () => {
    const s = createPadState();
    s.update([snap()], 0);
    const out = run(s, ["rt"], 16, 16 + 1100);
    const repeats = kinds(out).filter((k) => k === "rt:repeat").length;
    expect(kinds(out)[0]).toBe("rt:press");
    expect(repeats).toBe(4);
  });
});

describe("the D-pad", () => {
  it("repeats after 400 ms, then every 110 ms, then every 70 ms after eight repeats", () => {
    const s = createPadState();
    s.update([snap()], 0);
    const times: number[] = [];
    let press = 0;
    for (let t = 16; t <= 3000; t++) {
      const events = s.update([snap(["down"])], t);
      for (const e of events) {
        if (e.type !== "button") continue;
        if (e.kind === "press") press = t;
        else times.push(t - press);
      }
    }
    expect(press).toBe(16);
    expect(times[0]).toBe(TIMING.dirDelay);
    const gaps = times.slice(1).map((t, i) => t - times[i]!);
    expect(gaps.slice(0, 7)).toEqual(Array(7).fill(TIMING.dirRepeat));
    expect(gaps.slice(7, 12)).toEqual(Array(5).fill(TIMING.dirFast));
  });

  it("stops at release", () => {
    const s = createPadState();
    s.update([snap()], 0);
    run(s, ["left"], 16, 500);
    expect(kinds(s.update([snap()], 600))).toEqual(["left:release"]);
    expect(run(s, [], 616, 2000)).toEqual([]);
  });
});

describe("the left stick", () => {
  const stick = (x: number, y = 0) => [x, y, 0, 0];

  it("presses past 0.55 on the dominant axis and not before", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(s.update([snap([], stick(0.5))], 16)).toEqual([]);
    expect(kinds(s.update([snap([], stick(0.6))], 32))).toEqual(["right:press"]);
  });

  it("picks the dominant axis on a diagonal", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(kinds(s.update([snap([], stick(0.6, 0.9))], 16))).toEqual(["down:press"]);
  });

  it("holds through the hysteresis band and releases below 0.35", () => {
    const s = createPadState();
    s.update([snap()], 0);
    s.update([snap([], stick(0.9))], 16);
    expect(s.update([snap([], stick(0.4))], 32)).toEqual([]);
    expect(kinds(s.update([snap([], stick(0.3))], 48))).toEqual(["right:release"]);
    expect(s.update([snap([], stick(0.5))], 64)).toEqual([]);
  });

  it("repeats like the D-pad", () => {
    const s = createPadState();
    s.update([snap()], 0);
    const out = run(s, [], 16, 16 + TIMING.dirDelay + TIMING.dirRepeat + 16, stick(-1));
    expect(kinds(out)).toEqual(["left:press", "left:repeat", "left:repeat"]);
  });

  it("does not double up when the D-pad and the stick agree", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(kinds(s.update([snap(["up"], stick(0, -1))], 16))).toEqual(["up:press"]);
  });
});

describe("the right stick", () => {
  it("scrolls in proportion past a dead zone, with the frame time", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(s.update([snap([], [0, 0, 0, 0.1])], 16)).toEqual([]);
    const [full] = s.update([snap([], [0, 0, 0, 1])], 32);
    expect(full).toEqual({ type: "scroll", pad: 0, x: 0, y: 1, dt: 16 });
    const [half] = s.update([snap([], [0, 0, 0, -0.575])], 48);
    expect(half).toMatchObject({ type: "scroll", y: expect.closeTo(-0.5, 5) });
  });

  it("caps a long gap so a stalled frame does not jump", () => {
    const s = createPadState();
    s.update([snap()], 0);
    const [e] = s.update([snap([], [0, 0, 1, 0])], 2000);
    expect(e).toMatchObject({ type: "scroll", dt: 50 });
  });
});

describe("X: short press, or hold", () => {
  it("fires a press on release when let go before 450 ms", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(run(s, ["x"], 16, 400)).toEqual([]);
    expect(kinds(s.update([snap()], 416))).toEqual(["x:press", "x:release"]);
  });

  it("fires one hold at 450 ms and no press on release", () => {
    const s = createPadState();
    s.update([snap()], 0);
    const during = run(s, ["x"], 16, 2000);
    expect(kinds(during)).toEqual(["x:hold"]);
    expect(kinds(s.update([snap()], 2016))).toEqual(["x:release"]);
  });

  it("holds at the threshold exactly", () => {
    const s = createPadState();
    s.update([snap()], 0);
    s.update([snap(["x"])], 100);
    expect(kinds(s.update([snap(["x"])], 100 + TIMING.hold - 1))).toEqual([]);
    expect(kinds(s.update([snap(["x"])], 100 + TIMING.hold))).toEqual(["x:hold"]);
  });
});

describe("View: short press, or hold", () => {
  it("presses on release when let go before 450 ms", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(run(s, ["view"], 16, 400)).toEqual([]);
    expect(kinds(s.update([snap()], 416))).toEqual(["view:press", "view:release"]);
  });

  it("fires one hold and no press on release", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(kinds(run(s, ["view"], 16, 2000))).toEqual(["view:hold"]);
    expect(kinds(s.update([snap()], 2016))).toEqual(["view:release"]);
  });
});

describe("swallowing", () => {
  it("keeps a button held when a layer opens silent, release included, until it is let go", () => {
    const s = createPadState();
    s.update([snap()], 0);
    expect(kinds(s.update([snap(["down"])], 16))).toEqual(["down:press"]);
    s.swallowUntilRelease();
    expect(run(s, ["down"], 32, 2000)).toEqual([]);
    expect(s.update([snap()], 2016)).toEqual([]);
    expect(kinds(s.update([snap(["down"])], 2032))).toEqual(["down:press"]);
  });

  it("only swallows what is held, so a new press goes through", () => {
    const s = createPadState();
    s.update([snap()], 0);
    s.update([snap(["a"])], 16);
    s.swallowUntilRelease();
    expect(kinds(s.update([snap(["a", "b"])], 32))).toEqual(["b:press"]);
  });

  it("swallows whatever is held when the pad is first seen, and after a resync", () => {
    const s = createPadState();
    expect(s.update([snap(["a"])], 0)).toEqual([]);
    expect(s.update([snap()], 16)).toEqual([]);
    expect(kinds(s.update([snap(["a"])], 32))).toEqual(["a:press"]);
    s.resync();
    expect(s.update([snap(["a"])], 48)).toEqual([]);
    expect(s.update([snap()], 64)).toEqual([]);
  });
});

describe("A and B swap for an east-confirm layout", () => {
  const nintendo = "Pro Controller (Vendor: 057e Product: 2009)";
  const swap = (id: string) => id.includes("057e");

  it("reads the right-hand button as confirm and the bottom one as back", () => {
    const s = createPadState({ swapAB: swap });
    s.update([snap([], undefined, { id: nintendo })], 0);
    expect(kinds(s.update([snap(["b"], undefined, { id: nintendo })], 16))).toEqual(["a:press"]);
    s.update([snap([], undefined, { id: nintendo })], 32);
    expect(kinds(s.update([snap(["a"], undefined, { id: nintendo })], 48))).toEqual(["b:press"]);
  });

  it("leaves other pads alone", () => {
    const s = createPadState({ swapAB: swap });
    s.update([snap()], 0);
    expect(kinds(s.update([snap(["a"])], 16))).toEqual(["a:press"]);
  });
});

describe("several pads", () => {
  it("tracks each separately and forgets one that leaves", () => {
    const s = createPadState();
    s.update([snap([], undefined, { index: 0 }), snap([], undefined, { index: 1 })], 0);
    const events = s.update([snap(["a"], undefined, { index: 1 }), snap([], undefined, { index: 0 })], 16);
    expect(events).toEqual([{ type: "button", pad: 1, button: "a", kind: "press" }]);
    s.update([snap([], undefined, { index: 0 })], 32);
    expect(s.update([snap(["a"], undefined, { index: 1 }), snap([], undefined, { index: 0 })], 48)).toEqual([]);
  });
});

it("exposes the thresholds the spec names", () => {
  expect(STICK).toMatchObject({ press: 0.55, release: 0.35 });
  expect(TIMING).toMatchObject({ dirDelay: 400, dirRepeat: 110, dirFast: 70, dirFastAfter: 8, triggerRepeat: 250, hold: 450 });
});

describe("holdable: a screen without a hold action fires on press", () => {
  it("View presses at once when it is not a hold button, X keeps its hold", () => {
    const s = createPadState({ holdable: (b) => b === "x" });
    s.update([snap()], 0);
    expect(kinds(s.update([snap(["view"])], 16))).toEqual(["view:press"]);
    expect(kinds(run(s, ["view"], 32, 2000))).toEqual([]);
    expect(kinds(s.update([snap()], 2016))).toEqual(["view:release"]);
    expect(kinds(s.update([snap(["x"])], 2032))).toEqual([]);
  });

  it("is asked once per press, so a hold started stays a hold", () => {
    let on = true;
    const s = createPadState({ holdable: () => on });
    s.update([snap()], 0);
    s.update([snap(["view"])], 16);
    on = false;
    expect(kinds(run(s, ["view"], 32, 2000))).toEqual(["view:hold"]);
  });
});
