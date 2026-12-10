import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { PanelCut, PanelGrip } from "./PanelParts";
import { PanelGrid } from "./PanelGrid";
import { usePanel } from "./panelContext";
import { LayoutContext } from "../shell/layoutContext";
import { layoutFor } from "../shell/layout";
import { DisplayContext } from "../shell/display";

function Box({ id }: { id: string }) {
  const p = usePanel(id, "m");
  return (
    <section {...p?.props}>
      <button onClick={p?.toggle}>{id}</button>
      <button aria-label={`move ${id}`} {...p?.handle} />
    </section>
  );
}

function GripBox({ id }: { id: string }) {
  const p = usePanel(id, "m");
  return (
    <section {...p?.props}>
      <PanelGrip panel={p} title={id} />
    </section>
  );
}

function mockRects() {
  const box = (left: number, top: number, width: number, height: number) =>
    ({ left, top, width, height, right: left + width, bottom: top + height, x: left, y: top, toJSON: () => ({}) }) as DOMRect;
  return vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const id = (this as HTMLElement).dataset?.panel;
    if (id === "a") return box(0, 0, 692, 300);
    if (id === "b") return box(708, 0, 692, 300);
    return box(0, 0, 1400, 300);
  });
}

describe("PanelGrid", () => {
  beforeEach(() => localStorage.clear());

  it("marks the grid with its width tier so a narrow grid drops its column gaps", () => {
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    expect(document.querySelector(".pg")?.getAttribute("data-tier")).toBe("wide");
  });

  it("marks a grid narrower than 560px as narrow", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(300);
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    expect(document.querySelector(".pg")?.getAttribute("data-tier")).toBe("narrow");
    width.mockRestore();
  });

  it("opens a panel to full width and closes it on a second click", () => {
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.click(screen.getByText("a"));
    expect(document.querySelector("[data-panel=a]")?.getAttribute("data-open")).toBe("true");
    fireEvent.click(screen.getByText("a"));
    expect(document.querySelector("[data-open]")).toBeNull();
  });

  it("scrolls an opened panel into view and a closed one back, only when off screen", () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    const rect = vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue({ top: 5000, bottom: 5400, left: 0, right: 10, width: 10, height: 400, x: 0, y: 5000, toJSON: () => ({}) });
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.click(screen.getByText("b"));
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(scroll).toHaveBeenCalledWith({ block: "start", behavior: "smooth" });
    fireEvent.click(screen.getByText("b"));
    expect(scroll).toHaveBeenCalledTimes(2);
    rect.mockReturnValue({ top: 100, bottom: 300, left: 0, right: 10, width: 10, height: 200, x: 0, y: 100, toJSON: () => ({}) });
    fireEvent.click(screen.getByText("a"));
    expect(scroll).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getByText("a"));
    expect(scroll).toHaveBeenCalledTimes(2);
    rect.mockRestore();
  });

  it("moves a panel with the arrow keys and remembers the order per tab", () => {
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowDown" });
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}")).toEqual({ ord: { t: ["b", "a"] }, cols: {}, rows: {} });
    expect((document.querySelector("[data-panel=a]") as HTMLElement).style.order).toBe("200");
  });

  it("says where a keyboard move put the panel", () => {
    render(
      <PanelGrid tab="said">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowDown" });
    expect(screen.getByText("Moved a to position 2")).toHaveAttribute("aria-live", "polite");
  });

  it("in a right-to-left layout plain Left moves a panel later and Right earlier, as they look", () => {
    render(
      <div dir="rtl">
        <PanelGrid tab="t">
          <Box id="a" />
          <Box id="b" />
        </PanelGrid>
      </div>,
    );
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft" });
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").ord).toEqual({ t: ["b", "a"] });
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowRight" });
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").ord).toEqual({ t: ["a", "b"] });
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowDown" });
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").ord).toEqual({ t: ["b", "a"] });
  });

  it("marks the grid as sizable only on the desktop layout, so the resize pills show nowhere else", () => {
    const { unmount } = render(
      <PanelGrid tab="t">
        <Box id="a" />
      </PanelGrid>,
    );
    expect(document.querySelector(".pg")).toHaveAttribute("data-sizable", "true");
    unmount();
    render(
      <LayoutContext.Provider value={layoutFor(390)}>
        <PanelGrid tab="t">
          <Box id="a" />
        </PanelGrid>
      </LayoutContext.Provider>,
    );
    expect(document.querySelector(".pg")).not.toHaveAttribute("data-sizable");
  });

  it.each([
    ["the TV", true, false],
    ["a Steam Deck in the desktop screen mode", false, true],
  ])("on %s the grid is not sizable", (_, tv, deck) => {
    render(
      <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv, deck }}>
        <PanelGrid tab="t">
          <Box id="a" />
        </PanelGrid>
      </DisplayContext.Provider>,
    );
    expect(document.querySelector(".pg")).not.toHaveAttribute("data-sizable");
  });

  it("a finger held on a panel lifts it to drag, and one that moves first just scrolls", () => {
    vi.useFakeTimers();
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    const a = document.querySelector("[data-panel=a]") as HTMLElement;
    a.setPointerCapture = () => undefined;
    const press = (init: object) => fireEvent.pointerDown(a, { pointerId: 7, pointerType: "touch", button: 0, clientX: 40, clientY: 40, ...init });
    press({});
    fireEvent.pointerMove(window, { pointerId: 7, pointerType: "touch", clientX: 40, clientY: 90 });
    vi.advanceTimersByTime(500);
    expect(a.dataset.dragging).toBeUndefined();
    press({});
    vi.advanceTimersByTime(500);
    expect(a.dataset.dragging).toBe("true");
    vi.useRealTimers();
  });

  it("a panel that is new to a saved order takes its usual place beside its neighbour, not the end", () => {
    localStorage.setItem("moth-v24-panels", JSON.stringify({ ord: { t: ["c", "a"] } }));
    render(
      <PanelGrid tab="t">
        <Box id="first" />
        <Box id="a" />
        <Box id="b" />
        <Box id="c" />
      </PanelGrid>,
    );
    const at = (id: string) => Number((document.querySelector(`[data-panel=${id}]`) as HTMLElement).style.order);
    expect(["first", "a", "b", "c"].sort((x, y) => at(x) - at(y))).toEqual(["first", "c", "a", "b"]);
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").ord).toEqual({ t: ["c", "a"] });
  });

  it("ignores a stored order that is not a list of ids", () => {
    localStorage.setItem("moth-v24-panels", JSON.stringify({ ord: { t: [1, 2] } }));
    render(
      <PanelGrid tab="t">
        <Box id="a" />
      </PanelGrid>,
    );
    expect((document.querySelector("[data-panel=a]") as HTMLElement).style.order).toBe("1000");
  });

  const el = (id: string) => document.querySelector(`[data-panel=${id}]`) as HTMLElement;
  const fill = (id: string) => el(id).style.getPropertyValue("--fill");

  it("fills each row without any saved width", () => {
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
        <Box id="c" />
      </PanelGrid>,
    );
    expect(["a", "b", "c"].map(fill)).toEqual(["6", "6", "12"]);
  });

  it("ignores sizes saved in an older format", () => {
    localStorage.setItem("moth-v24-panels", JSON.stringify({ ord: { t: ["b", "a"] }, size: { t: { a: { span: 3 } } } }));
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    expect(fill("a")).toBe("6");
    expect(el("b").style.order).toBe("100");
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowUp" });
    expect(Object.keys(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}"))).toEqual(["cols", "rows", "ord"]);
  });

  it("resets the order for the whole tab", () => {
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowDown" });
    fireEvent.click(screen.getByText("Reset layout"));
    expect(el("a").style.order).toBe("1000");
    expect(screen.queryByText("Reset layout")).toBeNull();
  });

  it("reveals a panel that changed size and slides one that only moved", () => {
    const animate = vi.fn();
    const original = Element.prototype.animate;
    Element.prototype.animate = animate as never;
    const rect = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const e = this as HTMLElement;
      const open = e.dataset.open === "true";
      const left = e.dataset.panel === "b" ? (document.querySelector("[data-open=true]") ? 0 : 400) : 0;
      const width = e.dataset.panel === "a" && open ? 1000 : e.dataset.panel === "c" && document.querySelector("[data-open=true]") ? 600 : 300;
      return { top: 0, bottom: 100, left, right: left + width, width, height: 100, x: left, y: 0, toJSON: () => ({}) };
    });
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
        <Box id="c" />
      </PanelGrid>,
    );
    animate.mockClear();
    fireEvent.click(screen.getByText("a"));
    const frames = animate.mock.calls.map((c) => c[0]);
    expect(frames).toContainEqual([{ transform: "translate(400px, 0px)" }, { transform: "none" }]);
    const reveals = animate.mock.calls.filter((c) => c[0][0].clipPath !== undefined);
    expect(reveals.length).toBeGreaterThanOrEqual(1);
    for (const [kf] of reveals) {
      expect(kf[1]).toMatchObject({ transform: "none" });
    }
    expect(animate.mock.calls.every((c) => c[1].duration === 280)).toBe(true);
    rect.mockRestore();
    Element.prototype.animate = original;
  });

  it("shares a row's leftover columns evenly", () => {
    function Small({ id }: { id: string }) {
      const p = usePanel(id, "s");
      return <section {...p?.props} />;
    }
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(2000);
    render(
      <PanelGrid tab="t">
        <Small id="a" />
        <Small id="b" />
      </PanelGrid>,
    );
    expect(["a", "b"].map(fill)).toEqual(["6", "6"]);
    width.mockRestore();
  });

  it("packs three columns per small panel from 1800px", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(2000);
    render(
      <PanelGrid tab="t">
        {["a", "b", "c", "d"].map((id) => (
          <Box key={id} id={id} />
        ))}
      </PanelGrid>,
    );
    expect(["a", "b", "c", "d"].map(fill)).toEqual(["4", "4", "4", "12"]);
    width.mockRestore();
  });
  it("Shift+Arrow on the grip resizes a panel by a column, keeps it, and Reset layout clears it", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
        <Box id="c" />
      </PanelGrid>,
    );
    expect(["a", "b", "c"].map(fill)).toEqual(["6", "6", "12"]);
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft", shiftKey: true });
    expect(["a", "b", "c"].map(fill)).toEqual(["5", "7", "12"]);
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").cols).toEqual({ t: { a: 5 } });
    fireEvent.click(screen.getByText("Reset layout"));
    expect(["a", "b", "c"].map(fill)).toEqual(["6", "6", "12"]);
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").cols).toEqual({});
    width.mockRestore();
  });
  it("a narrowed full-width panel keeps its width and the next panel moves up beside it", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    function Big({ id }: { id: string }) {
      const p = usePanel(id, "l");
      return (
        <section {...p?.props}>
          <button aria-label={`move ${id}`} {...p?.handle} />
        </section>
      );
    }
    render(
      <PanelGrid tab="t">
        <Big id="a" />
        <Big id="b" />
        <Big id="c" />
      </PanelGrid>,
    );
    expect(["a", "b", "c"].map(fill)).toEqual(["12", "12", "12"]);
    const button = screen.getByLabelText("move a");
    for (let i = 0; i < 4; i++) fireEvent.keyDown(button, { key: "ArrowLeft", shiftKey: true });
    expect(["a", "b", "c"].map(fill)).toEqual(["8", "4", "12"]);
    width.mockRestore();
  });
  it("Shift+Down and Shift+Up set a height the whole row shares, with a density the contents can follow, and opening clears it", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    const tall = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(240);
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowUp", shiftKey: true });
    expect(el("a").dataset.density).toBe("glance");
    expect(el("b").style.getPropertyValue("--pn-h")).toBe("200px");
    tall.mockReturnValue(500);
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowDown", shiftKey: true });
    expect(el("a").dataset.density).toBe("roomy");
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").rows).toEqual({ t: { a: 544 } });
    fireEvent.click(screen.getByRole("button", { name: "a" }));
    expect(el("a").dataset.density).toBeUndefined();
    tall.mockRestore();
    width.mockRestore();
  });
  it("dragging a panel's right edge narrows it, its row mate fills the row, and the click after it does not open the panel", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    const rects = mockRects();
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    const grid = document.querySelector(".pg") as HTMLElement;
    grid.setPointerCapture = () => undefined;
    fireEvent.pointerMove(el("a"), { clientX: 688, clientY: 150, buttons: 0 });
    expect(grid.style.cursor).toBe("col-resize");
    fireEvent.pointerDown(el("a"), { pointerId: 1, button: 0, clientX: 688, clientY: 150 });
    fireEvent.pointerMove(grid, { pointerId: 1, clientX: 460, clientY: 150 });
    fireEvent.pointerUp(grid, { pointerId: 1, clientX: 460, clientY: 150 });
    expect(["a", "b"].map(fill)).toEqual(["4", "8"]);
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").cols).toEqual({ t: { a: 4 } });
    fireEvent.click(el("a"));
    expect(el("a")).not.toHaveAttribute("data-open");
    rects.mockRestore();
    width.mockRestore();
  });

  it("dragging a panel's bottom edge sets the row's height and a density the contents follow", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    const rects = mockRects();
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    const grid = document.querySelector(".pg") as HTMLElement;
    grid.setPointerCapture = () => undefined;
    fireEvent.pointerDown(el("a"), { pointerId: 1, button: 0, clientX: 300, clientY: 296 });
    fireEvent.pointerMove(grid, { pointerId: 1, clientX: 300, clientY: 200 });
    fireEvent.pointerUp(grid, { pointerId: 1, clientX: 300, clientY: 200 });
    expect(el("a").dataset.density).toBe("glance");
    expect(el("b").style.getPropertyValue("--pn-h")).toBe("200px");
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").rows).toEqual({ t: { a: 200 } });
    rects.mockRestore();
    width.mockRestore();
  });

  it("on the phone a panel stays fixed: no edge drag, no Shift+Arrow, and saved desktop sizes are ignored", () => {
    localStorage.setItem("moth-v24-panels", JSON.stringify({ ord: {}, cols: { t: { a: 4 } }, rows: { t: { a: 200 } } }));
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(390);
    const rects = mockRects();
    render(
      <LayoutContext.Provider value={layoutFor(390)}>
        <PanelGrid tab="t">
          <Box id="a" />
          <Box id="b" />
        </PanelGrid>
      </LayoutContext.Provider>,
    );
    const grid = document.querySelector(".pg") as HTMLElement;
    grid.setPointerCapture = () => undefined;
    expect(["a", "b"].map(fill)).toEqual(["12", "12"]);
    expect(el("a").style.getPropertyValue("--pn-h")).toBe("");
    const order = el("a").style.order;
    fireEvent.pointerDown(el("a"), { pointerId: 1, pointerType: "touch", button: 0, clientX: 300, clientY: 296 });
    fireEvent.pointerMove(grid, { pointerId: 1, pointerType: "touch", clientX: 300, clientY: 200 });
    fireEvent.pointerUp(grid, { pointerId: 1, pointerType: "touch", clientX: 300, clientY: 200 });
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowDown", shiftKey: true });
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft", shiftKey: true });
    expect(el("a").style.getPropertyValue("--pn-h")).toBe("");
    expect(el("a").dataset.density).toBeUndefined();
    expect(el("a").style.order).toBe(order);
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}")).toEqual({ ord: {}, cols: { t: { a: 4 } }, rows: { t: { a: 200 } } });
    rects.mockRestore();
    width.mockRestore();
  });

  it.each([
    ["the TV", true, false],
    ["a Steam Deck in the desktop screen mode", false, true],
  ])("on %s the edges and Shift+Arrow do not resize", (_, tv, deck) => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    const rects = mockRects();
    render(
      <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv, deck }}>
        <PanelGrid tab="t">
          <Box id="a" />
          <Box id="b" />
        </PanelGrid>
      </DisplayContext.Provider>,
    );
    const grid = document.querySelector(".pg") as HTMLElement;
    grid.setPointerCapture = () => undefined;
    fireEvent.pointerMove(el("a"), { clientX: 688, clientY: 150, buttons: 0 });
    expect(grid.style.cursor).toBe("");
    fireEvent.pointerDown(el("a"), { pointerId: 1, button: 0, clientX: 688, clientY: 150 });
    fireEvent.pointerMove(grid, { pointerId: 1, clientX: 460, clientY: 150 });
    fireEvent.pointerUp(grid, { pointerId: 1, clientX: 460, clientY: 150 });
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft", shiftKey: true });
    expect(["a", "b"].map(fill)).toEqual(["6", "6"]);
    expect(localStorage.getItem("moth-v24-panels")).toBeNull();
    rects.mockRestore();
    width.mockRestore();
  });

  it("in a right-to-left layout the panel's left edge resizes it, the guide sits under the panel and Shift+Left widens it", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    const box = (left: number, w: number) => ({ left, top: 0, width: w, height: 300, right: left + w, bottom: 300, x: left, y: 0, toJSON: () => ({}) }) as DOMRect;
    const rects = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const id = (this as HTMLElement).dataset?.panel;
      return id === "a" ? box(708, 692) : id === "b" ? box(0, 692) : box(0, 1400);
    });
    render(
      <div dir="rtl">
        <PanelGrid tab="t">
          <Box id="a" />
          <Box id="b" />
        </PanelGrid>
      </div>,
    );
    const grid = document.querySelector(".pg") as HTMLElement;
    grid.setPointerCapture = () => undefined;
    fireEvent.pointerMove(el("a"), { clientX: 1396, clientY: 150, buttons: 0 });
    expect(grid.style.cursor).toBe("");
    fireEvent.pointerMove(el("a"), { clientX: 712, clientY: 150, buttons: 0 });
    expect(grid.style.cursor).toBe("col-resize");
    fireEvent.pointerDown(el("a"), { pointerId: 1, button: 0, clientX: 712, clientY: 150 });
    const snap = grid.querySelector<HTMLElement>(".pn-snap")!;
    expect(snap.style.left).toBe("");
    expect(snap.style.right).toBe("0px");
    fireEvent.pointerMove(grid, { pointerId: 1, clientX: 940, clientY: 150 });
    fireEvent.pointerUp(grid, { pointerId: 1, clientX: 940, clientY: 150 });
    expect(["a", "b"].map(fill)).toEqual(["4", "8"]);
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft", shiftKey: true });
    expect(["a", "b"].map(fill)).toEqual(["5", "7"]);
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowRight", shiftKey: true });
    expect(["a", "b"].map(fill)).toEqual(["4", "8"]);
    rects.mockRestore();
    width.mockRestore();
  });

  it("the grip names resizing only where a panel can be resized", () => {
    const desktop = render(
      <PanelGrid tab="t">
        <GripBox id="Week" />
      </PanelGrid>,
    );
    const grip = screen.getByRole("button", { name: "Move Week: drag or use arrow keys. Shift and an arrow key resizes." });
    expect(grip).toHaveAttribute("title", "Drag to move. Drag the panel's right or bottom edge to resize.");
    desktop.unmount();
    render(
      <DisplayContext.Provider value={{ mode: "auto", setMode: () => {}, tv: false, deck: true }}>
        <PanelGrid tab="t">
          <GripBox id="Week" />
        </PanelGrid>
      </DisplayContext.Provider>,
    );
    expect(screen.getByRole("button", { name: "Move Week: drag or use arrow keys." })).toHaveAttribute("title", "Drag to move.");
  });

  it("no resize ever leaves a hole: every row adds up to twelve columns", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
        <Box id="c" />
        <Box id="d" />
        <Box id="e" />
      </PanelGrid>,
    );
    const rows = () => {
      const out: number[] = [];
      let used = 0;
      for (const id of ["a", "b", "c", "d", "e"]) {
        const span = Number(fill(id));
        if (used + span > 12) {
          out.push(used);
          used = 0;
        }
        used += span;
      }
      out.push(used);
      return out;
    };
    const steps: [string, string][] = [["a", "ArrowLeft"], ["a", "ArrowLeft"], ["c", "ArrowRight"], ["e", "ArrowLeft"], ["b", "ArrowRight"], ["d", "ArrowLeft"], ["d", "ArrowLeft"], ["c", "ArrowRight"], ["c", "ArrowRight"]];
    for (const [id, key] of steps) {
      fireEvent.keyDown(screen.getByLabelText(`move ${id}`), { key, shiftKey: true });
      expect(rows().every((r) => r === 12)).toBe(true);
    }
    width.mockRestore();
  });

  it("a panel alone in its row fills it, whatever width it was given", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    render(
      <PanelGrid tab="t">
        <Box id="a" />
      </PanelGrid>,
    );
    expect(fill("a")).toBe("12");
    const button = screen.getByLabelText("move a");
    for (let i = 0; i < 3; i++) fireEvent.keyDown(button, { key: "ArrowLeft", shiftKey: true });
    expect(fill("a")).toBe("12");
    width.mockRestore();
  });
  it("an opened panel keeps its place in the grid", () => {
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    const before = [el("a").style.order, el("b").style.order];
    fireEvent.click(screen.getByRole("button", { name: "b" }));
    expect(el("b").dataset.open).toBe("true");
    expect([el("a").style.order, el("b").style.order]).toEqual(before);
    fireEvent.click(screen.getByRole("button", { name: "b" }));
    expect([el("a").style.order, el("b").style.order]).toEqual(before);
  });

  it("resizing one panel gives its row mate the room back", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    render(
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
      </PanelGrid>,
    );
    fireEvent.keyDown(screen.getByLabelText("move b"), { key: "ArrowRight", shiftKey: true });
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft", shiftKey: true });
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").cols.t.b).toBeUndefined();
    width.mockRestore();
  });

  it("a resized panel keeps its size after the app is reopened", () => {
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1400);
    const grid = () => (
      <PanelGrid tab="t">
        <Box id="a" />
        <Box id="b" />
        <Box id="c" />
      </PanelGrid>
    );
    const first = render(grid());
    fireEvent.keyDown(screen.getByLabelText("move a"), { key: "ArrowLeft", shiftKey: true });
    expect(["a", "b", "c"].map(fill)).toEqual(["5", "7", "12"]);
    first.unmount();
    render(grid());
    expect(["a", "b", "c"].map(fill)).toEqual(["5", "7", "12"]);
    width.mockRestore();
  });
});

describe("PanelCut", () => {
  it("shows the hidden rows in place when there is no panel to open", () => {
    render(
      <div>
        <div data-testid="list">
          <p>one</p>
          <p style={{ display: "none" }}>two</p>
        </div>
        <PanelCut />
      </div>,
    );
    fireEvent.click(screen.getByRole("button", { name: "+1 more" }));
    expect(screen.getByTestId("list").dataset.all).toBe("true");
  });

  it("cuts the list again when its rows change", async () => {
    const ui = (rows: string[]) => (
      <div>
        <div data-testid="list">
          {rows.map((r) => (
            <p key={r} style={{ display: "none" }}>
              {r}
            </p>
          ))}
        </div>
        <PanelCut />
      </div>
    );
    const { rerender } = render(ui(["one"]));
    fireEvent.click(screen.getByRole("button", { name: "+1 more" }));
    rerender(ui(["two", "three"]));
    expect(await screen.findByRole("button", { name: "+2 more" })).toBeInTheDocument();
    expect(screen.getByTestId("list").dataset.all).toBeUndefined();
  });

  it("says how many rows a short panel hid and opens the panel", () => {
    const toggle = vi.fn();
    const ui = (hidden: boolean) => (
      <section data-panel="a">
        <h2 className="pn-title">
          <button type="button" onClick={toggle}>
            a
          </button>
        </h2>
        <div>
          <p>one</p>
          <p style={hidden ? { display: "none" } : undefined}>two</p>
          <p style={hidden ? { display: "none" } : undefined}>three</p>
        </div>
        <PanelCut />
      </section>
    );
    const { unmount } = render(ui(false));
    expect(screen.queryByRole("button", { name: /more/ })).toBeNull();
    unmount();
    render(ui(true));
    fireEvent.click(screen.getByRole("button", { name: "+2 more" }));
    expect(toggle).toHaveBeenCalledOnce();
  });
});
