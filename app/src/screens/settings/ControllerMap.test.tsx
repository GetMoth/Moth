import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ControllerMap } from "./ControllerMap";

const text = () => {
  const { container } = render(<ControllerMap />);
  return container.textContent ?? "";
};

describe("Controller map copy is the v24 text (Moth TV v24.dc.html, frames 1a and 1b)", () => {
  it("keeps the section titles and descriptions", () => {
    const t = text();
    for (const s of [
      "Controller map",
      "The same buttons do the same thing on every page. The prompt bar at the bottom says what they do here. It hides when the mouse or keyboard is used, and comes back on the next controller press.",
      "The prompt bar on Tonight",
      "Glyphs are neutral pills in every set: amber stays for \"now\". Switch keeps Nintendo's positions, so the confirm button is A on the right and Moth's X action moves to Y.",
      "From the desktop layout",
      "Focus",
    ])
      expect(t).toContain(s);
  });

  it("keeps the ten button explanations", () => {
    const t = text();
    for (const s of [
      "Move focus. Rows keep the focused item in the second slot.",
      "Select. Play on a focused cover.",
      "Back one step, close a dialog. Never quits Moth; does nothing on Tonight.",
      "Add to or remove from Up next. Hold for select mode.",
      "Filters and search on Library. Log missed time everywhere else.",
      "Previous / next page: Tonight · Library · Year",
      "Previous / next tab or row. Page jump in grids. Time on Tonight.",
      "Scroll long content: Year charts, the game card.",
      "Command list and Settings.",
      "Needs you inbox. Undo while a toast is showing.",
    ])
      expect(t).toContain(s);
  });

  it("keeps the four set names", () => {
    const t = text();
    for (const s of ["Xbox", "PlayStation", "Steam Deck", "Nintendo Switch"]) expect(t).toContain(s);
  });

  it("keeps the ten desktop-to-controller swaps", () => {
    const t = text();
    for (const s of [
      "Game card as a side sheet", "Full-screen game card, B returns to the cover you came from",
      "Hover controls on Up next (earlier, later, remove)", "X on a queued cover opens a short list: Move earlier, Move later, Remove",
      "Drag to reorder Up next", "Move mode from that list: ← → carries the cover, A drops it",
      "Checkbox on hover for bulk select", "Hold X, or Select from the Menu, then A ticks covers",
      "Date pickers (Log missed time, Finish by)", "A row of days, and week chips for Finish by",
      "Typing in search and New shelf", "On-screen keyboard; Steam + X opens the Deck's own",
      "⌘K command palette", "Menu opens the same list of actions, D-pad to choose",
      "Chart tooltips on hover", "D-pad steps through bars and days; the value shows in the key figure",
      "Store sign-in in a browser tab", "\"Finish on your computer\": QR code and a short link",
      "Small hit areas and dense grids", "6 covers a row on TV, 5 on the Deck, every target at least 64px",
    ])
      expect(t).toContain(s);
  });

  it("keeps the five focus rules", () => {
    const t = text();
    for (const s of [
      "Focus starts on the most likely action: Play on the top pick, Pause while recording, the first cover on Library.",
      "Each page remembers where focus was. LB/RB back to it lands on the same cover.",
      "Data refreshes never move focus. If the focused game leaves a row, focus goes to its neighbour.",
      "B always goes back one step. Nothing traps focus; dialogs keep focus inside until closed.",
      "Reduce motion: no lift, the ring only.",
    ])
      expect(t).toContain(s);
  });
});
