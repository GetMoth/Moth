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
      "The prompt bar shows what each button does. It hides on mouse or keyboard use.",
      "The prompt bar on Plan",
      "Switch uses Nintendo's layout: confirm is A on the right, and Moth's X action moves to Y.",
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
      "Back one step or close a dialog. Does nothing on Plan.",
      "Add to or remove from the queue. Hold for select mode.",
      "Filters and search on Library, Status on the game card. Log missed play everywhere else.",
      "Previous / next page: Plan · Library · Stats",
      "Previous / next tab or row. Page jump in grids. Less or more time on Plan.",
      "Scroll long content: Stats charts, the game card.",
      "Command list and Settings.",
      "Notifications. Undo while a message is showing.",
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
      "Hover controls on the queue (earlier, later, remove)", "X on a queued cover opens a short list: Move earlier, Move later, Move with the D-pad, Remove from queue",
      "Drag to reorder the queue", "Choose Move with the D-pad from that list: ← → moves the cover, A places it",
      "Checkbox on hover for bulk select", "Hold X, or choose Select games from the Menu, then press A to tick covers",
      "Date pickers (Log missed play, Finish by)", "A row of days, and week buttons for Finish by",
      "Typing in search and New list", "On-screen keyboard; Steam + X opens the Deck's own",
      "⌘K command palette", "Menu opens the same list of actions; choose with the D-pad",
      "Chart tooltips on hover", "D-pad steps through bars and days; the value shows in the chart's main number",
      "Store sign-in in a browser tab", "\"Finish on your computer\": QR code and a short link",
      "Small hit areas and dense grids", "6 covers per row on TV, 5 on Steam Deck, every target at least 64px",
    ])
      expect(t).toContain(s);
  });

  it("keeps the five focus rules", () => {
    const t = text();
    for (const s of [
      "Focus starts on the most likely action.",
      "Each page remembers its focus.",
      "Refreshes never move focus.",
      "B goes back one step. Dialogs keep focus until closed.",
      "Reduce motion: focus ring only.",
    ])
      expect(t).toContain(s);
  });
});
