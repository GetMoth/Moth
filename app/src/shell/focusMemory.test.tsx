import { act, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it } from "vitest";
import { DisplayContext } from "./display";
import { focusKey, forgetFocus, neighbourKey, rememberedFocus, slotOf, useFocusMemory } from "./focusMemory";

describe("focus keys", () => {
  it("name the slot and the game, never an index", () => {
    expect(focusKey("up", "570")).toBe("up:570");
    expect(focusKey("hero", "570", "play")).toBe("hero:570:play");
    expect(slotOf("hero:570:play")).toBe("hero");
    expect(focusKey("up", "gog:1")).toBe(focusKey("up", "gog:1"));
  });
});

describe("neighbourKey", () => {
  const order = ["hero:1:play", "pick:2:play", "pick:3:play", "up:4", "up:5", "up:6"];
  const present = (...gone: string[]) => new Set(order.filter((k) => !gone.includes(k)));

  it("prefers the next one in the same row", () => {
    expect(neighbourKey(order, "up:5", present("up:5"))).toBe("up:6");
  });

  it("falls back to the one before when the row ends", () => {
    expect(neighbourKey(order, "up:6", present("up:6"))).toBe("up:5");
  });

  it("stays in the row even when another row is closer", () => {
    expect(neighbourKey(order, "up:4", present("up:4", "up:5"))).toBe("up:6");
    expect(neighbourKey(order, "pick:3:play", present("pick:3:play"))).toBe("pick:2:play");
  });

  it("leaves the row when it is empty, taking the closest other stop", () => {
    expect(neighbourKey(order, "up:4", present("up:4", "up:5", "up:6"))).toBe("pick:3:play");
    expect(neighbourKey(["up:4"], "up:4", new Set())).toBeNull();
  });

  it("answers null for a key it never recorded", () => {
    expect(neighbourKey(order, "up:9", present())).toBeNull();
  });
});

type Row = { slot: string; id: string; start?: boolean };

function Page({ page, rows }: { page: string; rows: Row[] }) {
  const ref = useFocusMemory(page);
  return (
    <div ref={ref}>
      {rows.map((r) => (
        <button key={`${r.slot}${r.id}`} type="button" data-focus-key={focusKey(r.slot, r.id)} data-pad-start={r.start ? "" : undefined}>
          {r.slot}-{r.id}
        </button>
      ))}
    </div>
  );
}

function Host({ initial, tv = true, page = "p" }: { initial: Row[]; tv?: boolean; page?: string }) {
  const [rows, setRows] = useState(initial);
  return (
    <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv, deck: false }}>
      <button type="button" onClick={() => setRows(rows.filter((r) => r.id !== "2"))}>
        drop 2
      </button>
      <button type="button" onClick={() => setRows(rows.map((r) => ({ ...r })).reverse())}>
        reverse
      </button>
      <button type="button" onClick={() => setRows([{ slot: "x", id: "start", start: true }, ...rows.slice(1)])}>
        replace start
      </button>
      <Page page={page} rows={rows} />
    </DisplayContext.Provider>
  );
}

const rows: Row[] = [
  { slot: "a", id: "1", start: true },
  { slot: "a", id: "2" },
  { slot: "a", id: "3" },
  { slot: "b", id: "4" },
];

beforeEach(() => {
  forgetFocus();
  document.documentElement.setAttribute("data-input", "pad");
});

describe("useFocusMemory", () => {
  it("starts on the page's start target", () => {
    render(<Host initial={rows} />);
    expect(screen.getByText("a-1")).toHaveFocus();
  });

  it("does nothing outside TV mode", () => {
    render(<Host initial={rows} tv={false} />);
    expect(document.body).toHaveFocus();
  });

  it("remembers the focused stop by key and restores it when the page comes back", () => {
    const first = render(<Host initial={rows} />);
    act(() => screen.getByText("a-3").focus());
    expect(rememberedFocus("p")).toBe("a:3");
    first.unmount();
    render(<Host initial={rows} />);
    expect(screen.getByText("a-3")).toHaveFocus();
  });

  it("does not steal focus from something that already has it", () => {
    render(
      <>
        <button type="button">outside</button>
      </>,
    );
    screen.getByText("outside").focus();
    render(<Host initial={rows} />);
    expect(screen.getByText("outside")).toHaveFocus();
  });

  it("a refresh that rebuilds the nodes keeps focus on the same key", async () => {
    render(<Host initial={rows} />);
    act(() => screen.getByText("a-3").focus());
    act(() => screen.getByText("reverse").click());
    await waitFor(() => expect(screen.getByText("a-3")).toHaveFocus());
  });

  it("when the focused game leaves its row, focus goes to the neighbour recorded at the last focus", async () => {
    render(<Host initial={rows} />);
    act(() => screen.getByText("a-2").focus());
    act(() => screen.getByText("drop 2").click());
    await waitFor(() => expect(screen.getByText("a-3")).toHaveFocus());
  });

  it("the start target gives focus to its replacement, as Play becomes Pause", async () => {
    render(<Host initial={[{ slot: "a", id: "1", start: true }, { slot: "a", id: "2" }]} />);
    expect(screen.getByText("a-1")).toHaveFocus();
    act(() => screen.getByText("replace start").click());
    await waitFor(() => expect(screen.getByText("x-start")).toHaveFocus());
  });

  it("leaves focus alone while a dialog is open", async () => {
    render(<Host initial={rows} />);
    act(() => screen.getByText("a-2").focus());
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    document.body.append(dialog);
    act(() => screen.getByText("drop 2").click());
    await act(async () => {});
    expect(screen.getByText("a-3")).not.toHaveFocus();
    dialog.remove();
  });

  it("keeps pages apart", () => {
    const one = render(<Host initial={rows} page="one" />);
    act(() => screen.getByText("a-3").focus());
    one.unmount();
    const other = render(<Host initial={rows} page="two" />);
    expect(screen.getByText("a-1")).toHaveFocus();
    other.unmount();
    expect(rememberedFocus("one")).toBe("a:3");
  });
});

describe("useFocusMemory and dialogs", () => {
  it("when a dialog that opened over a focus-less page closes, focus lands on the start target", async () => {
    render(<Host initial={rows} />);
    act(() => (document.activeElement as HTMLElement | null)?.blur());
    expect(document.body).toHaveFocus();
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    act(() => void document.body.append(dialog));
    await act(async () => {});
    expect(document.body).toHaveFocus();
    act(() => dialog.remove());
    await waitFor(() => expect(screen.getByText("a-1")).toHaveFocus());
  });
});

describe("start groups", () => {
  function Group({ rows }: { rows: Array<{ id: string; start?: boolean }> }) {
    const ref = useFocusMemory("g");
    return (
      <div ref={ref}>
        {rows.map((r) => (
          <button key={r.id} type="button" data-focus-key={focusKey("hero", r.id)} data-pad-start={r.start ? "group" : undefined}>
            hero-{r.id}
          </button>
        ))}
        <button type="button" data-focus-key={focusKey("up", "1")}>
          up-1
        </button>
      </div>
    );
  }
  const wrap = (rows: Array<{ id: string; start?: boolean }>) => (
    <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv: true, deck: false }}>
      <Group rows={rows} />
    </DisplayContext.Provider>
  );

  it("another stop in the start target's slot hands focus to the new start target when it leaves", async () => {
    const view = render(wrap([{ id: "stop" }, { id: "pause", start: true }]));
    act(() => screen.getByText("hero-stop").focus());
    view.rerender(wrap([{ id: "play", start: true }]));
    await waitFor(() => expect(screen.getByText("hero-play")).toHaveFocus());
  });
});
