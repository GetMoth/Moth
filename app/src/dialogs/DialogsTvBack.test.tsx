import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { DialogRequest } from "../shell/context";
import { forgetFocus } from "../shell/focusMemory";
import { renderTv } from "../screens/tonight/tvHarness";

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

const REQUESTS: [string, DialogRequest][] = [
  ["swap", { kind: "swap" }],
  ["add", { kind: "add" }],
  ["shortcuts", { kind: "shortcuts" }],
  ["send-report", { kind: "send-report" }],
  ["same", { kind: "same", appid: "1145360" }],
  ["art", { kind: "art", appid: "1145360" }],
  ["how", { kind: "how", appid: "1145360", name: "Hades" }],
  ["winsupport", { kind: "winsupport" }],
  ["start", { kind: "start", appid: "1145360", name: "Hades", file: "/games/hades/Hades.exe", folder: "/games/hades" }],
  ["umu", { kind: "umu", help: { title: "Install umu", body: "Windows games need umu.", command: "sudo pacman -S umu-launcher", link: null, link_label: "Open", copy_label: "Copy", check_label: "Check again", timer_note: "Play keeps the timer." } }],
  ["wontstart", { kind: "wontstart", failure: { appid: "1145360", name: "Hades", reason: "The game closed right after starting.", cause: "closed_right_away", fixes: [] } }],
  ["place", { kind: "place", group: "acct|2026-09-14|2026-09-24" }],
  ["unmatched", { kind: "unmatched", id: "/home/mira/Games/Heroic/Tunic" }],
];

describe("B on the pad closes every dialog and returns focus to the opener", () => {
  it.each(REQUESTS)("%s", async (_name, request) => {
    const tv = renderTv({}, "tonight");
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    const opener = document.createElement("button");
    opener.textContent = "Opener";
    document.body.appendChild(opener);
    opener.focus();
    act(() => tv.shell.current!.openDialog(request));
    await screen.findByRole("dialog");
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(opener).toHaveFocus();
    opener.remove();
  });
});
