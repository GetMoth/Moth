import { describe, expect, it } from "vitest";
import { promptsFor, screenForLayer, type PromptScreen } from "./prompts";

const labels = (s: PromptScreen, state = {}) => promptsFor(s, state).map((q) => `${q.button}:${q.label}`);
describe("promptsFor", () => {

  it("Move mode is the D-pad to carry, A to drop and B to put it back", () => {
    expect(labels("tonight", { moving: true })).toEqual(["dpad:Move", "a:Place", "b:Cancel"]);
    expect(labels("tonight", { live: true, moving: true })).toEqual(["dpad:Move", "a:Place", "b:Cancel"]);
  });

  it("Library opens the card on A, toggles Up next on X, opens filters and search on Y and jumps a shelf on the triggers", () => {
    expect(labels("library")).toEqual(["a:Open", "x:Queue", "y:Filters and search", "lt:Previous list", "rt:Next list", "lb:Plan", "rb:Stats", "menu:Commands", "view:Notifications"]);
  });

  it("the All games grid pages with the triggers and B goes back to the shelves", () => {
    expect(labels("library", { grid: true })).toEqual(["a:Open", "x:Queue · hold to select", "y:Filters and search", "lt:Page up", "rt:Page down", "b:Lists", "lb:Plan", "rb:Stats", "menu:Commands"]);
  });

  it("Library search is the keyboard's buttons, select mode is A choose and B leave, and select wins over the grid", () => {
    expect(labels("library", { searching: true })).toEqual(["a:Type", "x:Delete", "y:Space", "menu:Show results", "b:Close"]);
    expect(labels("keyboard")).toEqual(labels("library", { searching: true }));
    expect(labels("library", { selecting: true, grid: true })).toEqual(["a:Choose", "x:Select", "b:Leave select mode"]);
    expect(labels("filters")).toEqual(["a:Tick", "x:Clear filters", "b:Close"]);
  });

  it("Year scrolls with the right stick and leaves LB to the top bar, which already shows it", () => {
    expect(labels("year")).not.toContain("lb:Library");
    expect(labels("year")).toContain("rs:Scroll");
  });

  it("the game card plays on A, toggles Up next on X, opens the status on Y, steps sections with the bumpers and scrolls with the right stick", () => {
    expect(labels("card")).toEqual(["a:Play", "x:Queue", "y:Status", "lb:Previous section", "rb:Next section", "rs:Scroll", "b:Back"]);
  });

  it("Log missed play saves with Menu, and a list is choose, move and close", () => {
    expect(labels("log")).toEqual(["a:Choose", "dpad:Move", "menu:Save", "b:Cancel"]);
    expect(labels("choice")).toEqual(["a:Choose", "dpad:Move", "b:Close"]);
  });

  it("Year logs missed time on Y", () => {
    expect(labels("year")).toContain("y:Log missed play");
  });

  it("Settings lists the groups with the D-pad and enters a group's rows with right; inside the rows A changes and B steps back out", () => {
    expect(labels("settings")).toEqual(["dpad:Group", "right:Enter", "menu:Commands", "view:Notifications"]);
    expect(labels("settings", { rows: true })).toEqual(["a:Change", "dpad:Move", "b:Back", "menu:Commands", "view:Notifications"]);
  });

  it("Year names the tabs LT and RT go to, drops a side with no neighbour, and offers Play your monthly recap while it has focus", () => {
    expect(labels("year", { tab: "overview", next: "Sessions" })).toEqual(["a:Select", "dpad:Move", "rt:Sessions", "rs:Scroll", "x:Arrange", "y:Log missed play", "menu:Commands", "view:Notifications"]);
    expect(labels("year", { tab: "overview", rewind: true, next: "Sessions" })[0]).toBe("a:Play your monthly recap");
    expect(labels("year", { tab: "time", prev: "Sessions", next: "Games" })).toEqual(["a:Select", "dpad:Bars", "lt:Sessions", "rt:Games", "rs:Scroll", "x:Arrange", "y:Log missed play", "menu:Commands", "view:Notifications"]);
    expect(labels("year", { tab: "taste", prev: "Stores" })).not.toContain("rt:Next tab");
  });

  it("the Notifications chooses on A and closes on View or B, the palette runs on A, and a number dialog is Done on Menu", () => {
    expect(labels("inbox")).toEqual(["a:Choose", "dpad:Move", "view:Close", "b:Close"]);
    expect(labels("palette")).toEqual(["a:Run", "dpad:Move", "y:Search", "menu:Close", "b:Close"]);
    expect(labels("step")).toEqual(["a:Change", "dpad:Move", "menu:Done", "b:Close"]);
  });

  it("Rewind matches the implemented map: A next, X pause, shoulders chapters, triggers five, B close", () => {
    expect(labels("rewind")).toEqual(["a:Next", "x:Pause", "lb:Previous section", "rb:Next section", "lt:Back 5", "rt:Forward 5", "b:Close"]);
  });

  it("dialogs confirm with A and cancel with B", () => {
    expect(labels("dialog")).toEqual(["a:Choose", "dpad:Move", "b:Cancel"]);
  });

  it("every label starts with a capital, has no exclamation mark and no other capitalised word", () => {
    for (const s of ["tonight", "library", "card", "year", "settings", "rewind", "dialog", "inbox", "palette", "menu", "log", "keyboard", "filters", "choice", "step"] as const) {
      for (const q of [...promptsFor(s), ...promptsFor(s, { grid: true })]) {
        expect(q.label).not.toMatch(/!/);
        expect(q.label).toMatch(/^[A-Z]/);
        expect(q.label.slice(1).replace("Queue", "up next").replace("Monthly recap", "rewind")).not.toMatch(/\s[A-Z]/);
      }
    }
  });
});

describe("coming back and controller disconnected", () => {
  it("the Welcome back layer offers A Choose, X Mark finished and B Not now (frame 1s)", () => {
    expect(labels("comingback")).toEqual(["a:Choose", "dpad:Move", "x:Mark finished", "b:Not now"]);
    expect(labels("comingback", { finished: true })).toEqual(["a:Choose", "dpad:Move", "b:Not now"]);
  });

  it("the disconnect overlay says only that a button dismisses it", () => {
    expect(labels("padlost")).toEqual(["a:Dismiss"]);
  });

  it("both layers have their own prompt screens", () => {
    expect(screenForLayer("comingback")).toBe("comingback");
    expect(screenForLayer("padlost")).toBe("padlost");
  });
});

describe("screenForLayer", () => {
  it("maps layers to a prompt screen and sends every dialog to the shared list", () => {
    expect(screenForLayer("rewind")).toBe("rewind");
    expect(screenForLayer("game")).toBe("card");
    expect(screenForLayer("profile")).toBe("menu");
    expect(screenForLayer("log")).toBe("log");
    expect(screenForLayer("choice")).toBe("choice");
    expect(screenForLayer("swap")).toBe("dialog");
    expect(screenForLayer("sent-report")).toBe("dialog");
  });
});
