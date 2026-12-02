import { act, fireEvent, screen } from "@testing-library/react";
import { useToast, type ToastFn } from "../../components/toast-context";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dismissal } from "../../shell/repairDismissal";
import { wantSection } from "../../screens/settings/target";
import { NeedsDecision } from "../../screens/settings/NeedsDecision";
import { focusName, hints, mountAudit, settle, until } from "./auditHarness";

afterEach(() => {
  window.history.replaceState(null, "", "/");
  dismissal.hidden = false;
});

const MENU_AND_VIEW = ["menu:Commands", "view:Notifications"];

describe("controller audit: first run", () => {
  it("Stores opens on Connect with Connect, Skip for now and Back", async () => {
    const t = mountAudit({ firstRun: true, query: "firstrun=sources_idle" });
    await until(() => screen.getByRole("heading", { name: /Where do you play/ }));
    await settle();
    expect(focusName()).toBe("Connect");
    expect(hints(t.shell)).toEqual(["a:Connect", "x:Pair a device", "y:Skip for now", "dpad:Move", "b:Back"]);
  });

  it("Stores offers Pair a device on X; the pairing card opens on Show a code and B closes it without leaving first run", async () => {
    const t = mountAudit({ firstRun: true, query: "firstrun=sources_idle" });
    await until(() => screen.getByRole("heading", { name: /Where do you play/ }));
    await settle();
    expect(hints(t.shell)).toEqual(["a:Connect", "x:Pair a device", "y:Skip for now", "dpad:Move", "b:Back"]);
    await t.press("x");
    await settle();
    expect(focusName()).toMatch(/^Show a code/);
    expect(hints(t.shell)).toEqual(["a:Select", "dpad:Move", "b:Close"]);
    await t.press("a");
    await until(() => screen.getByTestId("pair-code"));
    expect(hints(t.shell)).toEqual(["y:New code", "b:Cancel"]);
    await t.press("b");
    await until(() => expect(screen.queryByRole("dialog", { name: /Pair/ })).toBeNull());
    expect(document.querySelector(".fr-root")).not.toBeNull();
  });

  it("the Deck keypad opens on 0, types with A, deletes with B, joins with Y and moves with the right stick", async () => {
    const t = mountAudit({ firstRun: true, deck: true, query: "firstrun=sources_idle&scene=pair-typed" });
    await until(() => screen.getByRole("heading", { name: /Where do you play/ }));
    await settle();
    await t.press("x");
    await until(() => expect(document.querySelector(".pair-keypad")).not.toBeNull());
    await settle();
    expect(focusName()).toBe("0");
    expect(hints(t.shell)).toEqual(["a:Type", "b:Delete", "y:Join", "right:Move"]);
    expect(document.querySelector("[data-stick-focus]")).not.toBeNull();
    await t.press("a");
    expect(screen.getByTestId("pair-slots")).toHaveTextContent("0");
    await t.press("b");
    expect(screen.getByTestId("pair-slots")).toHaveTextContent("");
    expect(screen.getByTestId("pair-slots").querySelector("[data-filled]")).toBeNull();
  });
});

describe("controller audit: settings", () => {
  it("sync status opens on Sync now; Y syncs, X pairs, B goes back", async () => {
    wantSection("devices");
    const t = mountAudit({ screen: "settings" });
    await settle();
    fireEvent.click(await screen.findByRole("button", { name: /^Sync: / }));
    await settle();
    await settle();
    expect(focusName()).toMatch(/^Sync now/);
    expect(hints(t.shell)).toEqual(["a:Open", "y:Sync now", "x:Pair a device", "dpad:Move", "b:Back"]);
    await t.press("x");
    await settle();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await t.press("b");
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
    await t.press("b");
    await settle();
    expect(hints(t.shell)).toEqual(["dpad:Group", "right:Enter", ...MENU_AND_VIEW]);
  });

  it("Needs your decision says Use suggestion on Y while a row has focus", async () => {
    wantSection("devices");
    const t = mountAudit({ screen: "settings", extra: <NeedsDecision /> });
    const region = await screen.findByRole("region", { name: "Needs your decision" });
    act(() => region.querySelector<HTMLElement>("button")!.focus());
    await settle();
    expect(hints(t.shell)).toEqual(["a:Choose", "y:Use suggestion", "dpad:Move", "b:Later"]);
  });

  it("the problems list opens on its first row; X sends a report, B collapses", async () => {
    wantSection("help");
    const t = mountAudit({ screen: "settings" });
    await settle();
    const nav = document.querySelector<HTMLElement>('.st-nav-item[data-group="help"]');
    if (nav) fireEvent.click(nav);
    await settle();
    await until(() => expect(document.querySelector(".st-problem-head")).not.toBeNull());
    const head = document.querySelector<HTMLElement>(".st-problem-head")!;
    act(() => head.focus());
    await settle();
    expect(hints(t.shell)).toEqual(["a:Open", "x:Send a report", "dpad:Move", "b:Collapse"]);
    await t.press("a");
    await settle();
    expect(head.getAttribute("aria-expanded")).toBe("true");
    await t.press("b");
    expect(head.getAttribute("aria-expanded")).toBe("false");
    await t.press("x");
    await until(() => screen.getByRole("dialog"));
  });
});

describe("controller audit: Send a report", () => {
  it("opens on Send; A sends, Y saves, B closes, the right stick moves focus", async () => {
    const t = mountAudit();
    await settle();
    act(() => t.shell.current!.openDialog({ kind: "send-report" }));
    await until(() => screen.getByRole("dialog"));
    await settle();
    expect(focusName()).toMatch(/^Send/);
    expect(hints(t.shell)).toEqual(["a:Send", "y:Save to file", "b:Close", "right:Move"]);
    expect(document.querySelector(".dialog [data-stick-focus]")).not.toBeNull();
    await t.press("b");
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("controller audit: banner and toast on View and X", () => {
  let toast: ToastFn = () => undefined;
  const Grab = () => {
    toast = useToast();
    return null;
  };

  it("the banner names View Send a report and never takes focus; a short View sends, a hold dismisses", async () => {
    const t = mountAudit({ query: "scene=repair" });
    await until(() => screen.getByTestId("repair-banner"));
    await settle();
    expect(hints(t.shell)).toContain("view:Send a report");
    expect(document.querySelector(".m-repair")!.contains(document.activeElement)).toBe(false);
    await t.press("view", "hold");
    await settle();
    expect(screen.queryByTestId("repair-banner")).toBeNull();
    expect(hints(t.shell)).not.toContain("view:Send a report");
  });

  it("a short View on the banner opens Send a report", async () => {
    const t = mountAudit({ query: "scene=repair" });
    await until(() => screen.getByTestId("repair-banner"));
    await settle();
    await t.press("view");
    await until(() => screen.getByRole("dialog"));
  });

  it("a toast with Undo and an action takes View and X on the bar, and Undo beats the banner", async () => {
    const undo = vi.fn();
    const action = vi.fn();
    const t = mountAudit({ query: "scene=repair", extra: <Grab /> });
    await until(() => screen.getByTestId("repair-banner"));
    await settle();
    act(() => toast("Recording Hades", { undo, action: { label: "Not this game", run: action } }));
    await settle();
    expect(hints(t.shell)).toEqual(expect.arrayContaining(["view:Undo", "x:Not this game"]));
    await t.press("view");
    expect(undo).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog")).toBeNull();
    await settle();
    expect(hints(t.shell)).toContain("view:Send a report");
    act(() => toast("Again", { action: { label: "Not this game", run: action } }));
    await t.press("x");
    expect(action).toHaveBeenCalledOnce();
  });
});
