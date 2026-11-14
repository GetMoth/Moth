import { describe, expect, it } from "vitest";
import { promptsFor } from "./prompts";
import { stopOfElement, TIME_CHIPS } from "./focusedStop";

const bar = (state: object) => promptsFor("tonight", state).map((q) => `${q.button}:${q.label}`);

describe("Tonight's bar follows the focused stop", () => {
  it("the idle hero's Play is the v24 cold-start bar", () => {
    expect(bar({ slot: "hero", part: "play" })).toEqual(["a:Play", "x:Up next", "y:Log missed time", "lt:Less time", "rt:More time", "rb:Library"]);
  });

  it("the idle hero's Log a session says so on A", () => {
    expect(bar({ slot: "hero", part: "log" })[0]).toBe("a:Log a session");
  });

  it("the recording hero's Pause is the v24 live bar, and Resume when paused", () => {
    expect(bar({ slot: "hero", part: "pause", live: true })).toEqual(["a:Pause", "x:Up next", "y:Log missed time", "rb:Library"]);
    expect(bar({ slot: "hero", part: "pause", live: true, paused: true })[0]).toBe("a:Resume");
  });

  it("every other hero button names its own A", () => {
    expect(bar({ slot: "hero", part: "stop", live: true })[0]).toBe("a:Stop and save");
    expect(bar({ slot: "hero", part: "swap", live: true })[0]).toBe("a:Not this game?");
    expect(bar({ slot: "hero", part: "discard", live: true })[0]).toBe("a:Remove session");
  });

  it("a pick's Play says Play, even while recording, and keeps the time buttons", () => {
    const expected = ["a:Play", "x:Up next", "y:Log missed time", "lt:Less time", "rt:More time", "rb:Library"];
    expect(bar({ slot: "pick", part: "play", live: false })).toEqual(expected);
    expect(bar({ slot: "pick", part: "play", live: true })).toEqual(expected);
    expect(bar({ slot: "pick", part: "play", live: true, paused: true })).toEqual(expected);
  });

  it("an Up next cover plays on A and moves or removes on X", () => {
    expect(bar({ slot: "up" })).toEqual(["a:Play", "x:Move or remove", "y:Log missed time", "rb:Library"]);
    expect(bar({ slot: "up", live: true })).toEqual(bar({ slot: "up" }));
  });

  it("anywhere else (the top bar, a panel, the Plan stepper) is Select and Y, with no time buttons", () => {
    expect(bar({})).toEqual(["a:Select", "y:Log missed time", "rb:Library"]);
    expect(bar({ slot: "panel", live: true })).toEqual(bar({}));
  });

  it("the time chips themselves show the time buttons", () => {
    expect(bar({ slot: "chips" })).toEqual(["a:Select", "y:Log missed time", "lt:Less time", "rt:More time", "rb:Library"]);
  });

  it("X says Remove from Up next when the focused game is already queued", () => {
    expect(bar({ slot: "pick", part: "play", queued: true })[1]).toBe("x:Remove from Up next");
    expect(bar({ slot: "hero", part: "play", queued: true })[1]).toBe("x:Remove from Up next");
    expect(bar({ slot: "pick", part: "play", queued: false })[1]).toBe("x:Up next");
    expect(bar({ slot: "up", queued: true })[1]).toBe("x:Move or remove");
  });

  it("Move mode wins over the stop", () => {
    expect(bar({ slot: "up", moving: true })).toEqual(["dpad:Move", "a:Drop", "b:Cancel"]);
  });

  it("no stop shows more than the six buttons v24 draws", () => {
    for (const slot of ["hero", "pick", "up", "chips", undefined]) for (const live of [false, true]) expect(bar({ slot, part: "play", live }).length).toBeLessThanOrEqual(6);
  });
});

describe("stopOfElement", () => {
  const el = (key: string, game?: string) => {
    const e = document.createElement("button");
    e.setAttribute("data-focus-key", key);
    if (game) e.setAttribute("data-game", game);
    return e;
  };

  it("reads slot, game and part, appids with colons included", () => {
    expect(stopOfElement(el("hero:123:pause", "123"))).toEqual({ slot: "hero", appid: "123", part: "pause" });
    expect(stopOfElement(el("pick:gog:55:play", "gog:55"))).toEqual({ slot: "pick", appid: "gog:55", part: "play" });
    expect(stopOfElement(el("up:gog:55", "gog:55"))).toEqual({ slot: "up", appid: "gog:55", part: undefined });
    expect(stopOfElement(document.createElement("button"))).toBeNull();
  });

  it("a radio in the time chips is the chips stop", () => {
    const group = document.createElement("div");
    group.setAttribute("role", "radiogroup");
    group.className = TIME_CHIPS;
    const radio = document.createElement("input");
    group.append(radio);
    expect(stopOfElement(radio)).toEqual({ slot: "chips", appid: "", part: undefined });
  });
});
