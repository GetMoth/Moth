import { describe, expect, it } from "vitest";
import { arrowBelongsToField, focusIsOutside, focusables, moveFocus, pickElement } from "./spatialNav";
import { ARROWS } from "./tv";

const RIGHT = ARROWS.ArrowRight!;
const DOWN = ARROWS.ArrowDown!;

describe("arrowBelongsToField", () => {
  it("leaves arrows to textareas and selects", () => {
    expect(arrowBelongsToField("TEXTAREA", undefined, RIGHT)).toBe(true);
    expect(arrowBelongsToField("SELECT", undefined, DOWN)).toBe(true);
  });

  it("leaves left/right to text inputs but not up/down, and never to toggles", () => {
    expect(arrowBelongsToField("INPUT", "text", RIGHT)).toBe(true);
    expect(arrowBelongsToField("INPUT", "text", DOWN)).toBe(false);
    expect(arrowBelongsToField("INPUT", "checkbox", RIGHT)).toBe(false);
    expect(arrowBelongsToField("INPUT", "radio", RIGHT)).toBe(false);
  });

  it("ignores everything else", () => {
    expect(arrowBelongsToField("BUTTON", undefined, RIGHT)).toBe(false);
    expect(arrowBelongsToField(undefined, undefined, RIGHT)).toBe(false);
  });
});

function layout(rects: Array<[number, number]>) {
  document.body.innerHTML = '<div id="root"></div>';
  const root = document.getElementById("root")!;
  const buttons = rects.map(([left, top], i) => {
    const b = document.createElement("button");
    b.textContent = String(i);
    b.getBoundingClientRect = () => ({ left, top, width: 40, height: 20, right: left + 40, bottom: top + 20, x: left, y: top, toJSON: () => ({}) });
    root.append(b);
    return b;
  });
  return { root, buttons };
}

describe("pickElement and moveFocus", () => {
  it("picks the nearest element in the direction, skipping the active one", () => {
    const { buttons } = layout([[0, 0], [100, 0], [200, 0], [0, 100]]);
    expect(pickElement(buttons, buttons[0]!, RIGHT)).toBe(buttons[1]);
    expect(pickElement(buttons, buttons[0]!, DOWN)).toBe(buttons[3]);
    expect(pickElement(buttons, buttons[0]!, ARROWS.ArrowLeft!)).toBeUndefined();
  });

  it("lists only focusable elements that have a size", () => {
    const { root, buttons } = layout([[0, 0], [100, 0]]);
    buttons[1]!.getBoundingClientRect = () => ({ left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0, x: 0, y: 0, toJSON: () => ({}) });
    expect(focusables(root)).toEqual([buttons[0]]);
  });

  it("focuses the first element when focus is outside the scope", () => {
    const { root, buttons } = layout([[0, 0], [100, 0]]);
    expect(focusIsOutside(root, document.body)).toBe(true);
    expect(moveFocus(root, RIGHT)).toBe(true);
    expect(document.activeElement).toBe(buttons[0]);
    expect(focusIsOutside(root, buttons[0]!)).toBe(false);
  });

  it("moves focus along the direction and reports whether it handled the key", () => {
    const { root, buttons } = layout([[0, 0], [100, 0]]);
    buttons[0]!.focus();
    expect(moveFocus(root, RIGHT)).toBe(true);
    expect(document.activeElement).toBe(buttons[1]);
  });

  it("does nothing while a data-spatial=off element exists or nothing is focusable", () => {
    const { root, buttons } = layout([[0, 0], [100, 0]]);
    buttons[0]!.focus();
    const off = document.createElement("div");
    off.dataset.spatial = "off";
    document.body.append(off);
    expect(moveFocus(root, RIGHT)).toBe(false);
    expect(document.activeElement).toBe(buttons[0]);
    off.remove();
    expect(moveFocus(document.createElement("div"), RIGHT)).toBe(false);
  });

  it("scopes to an open dialog", () => {
    const { root, buttons } = layout([[0, 0], [100, 0]]);
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    const inner = document.createElement("button");
    inner.getBoundingClientRect = buttons[0]!.getBoundingClientRect;
    dialog.append(inner);
    root.append(dialog);
    expect(moveFocus(root, RIGHT)).toBe(true);
    expect(document.activeElement).toBe(inner);
  });

  it("scopes to a dialog portalled outside the shell root", () => {
    const { root, buttons } = layout([[0, 0], [100, 0]]);
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    const inner = document.createElement("button");
    inner.getBoundingClientRect = buttons[0]!.getBoundingClientRect;
    dialog.append(inner);
    document.body.append(dialog);
    buttons[0]!.focus();
    expect(moveFocus(root, RIGHT)).toBe(true);
    expect(document.activeElement).toBe(inner);
  });
});
