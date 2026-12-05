import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../api";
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

async function open(overrides: Partial<MothApi>, request: DialogRequest) {
  const tv = renderTv(overrides, "tonight");
  await waitFor(() => expect(tv.shell.current).not.toBeNull());
  act(() => tv.shell.current!.openDialog(request));
  return screen.findByRole("dialog");
}

describe("a failed action says so inside the dialog and keeps it open", () => {
  it("Add a game", async () => {
    const addGame = vi.fn().mockRejectedValue(new Error("Library is locked."));
    const dialog = await open({ addGame }, { kind: "add", query: "hades" });
    const user = userEvent.setup();
    const hit = await waitFor(() => {
      const found = dialog.querySelector<HTMLButtonElement>(".dg-hit");
      expect(found).not.toBeNull();
      return found!;
    });
    await user.click(hit);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Library is locked.");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("Try again for umu-launcher", async () => {
    const getProtonStatus = vi.fn().mockRejectedValue(new Error("Couldn't look."));
    const help = { title: "Install umu", body: "Windows games need umu.", command: "sudo pacman -S umu-launcher", link: null, link_label: "Open", copy_label: "Copy", check_label: "Try again", timer_note: "Play keeps the timer." };
    const dialog = await open({ getProtonStatus }, { kind: "umu", help });
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Try again" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Couldn't look.");
  });

  it("Send a report: Save to file", async () => {
    const saveReportToFile = vi.fn().mockRejectedValue(new Error("Disk is full."));
    const dialog = await open({ saveReportToFile }, { kind: "send-report" });
    const save = await within(dialog).findByRole("button", { name: /Save/ });
    await userEvent.setup().click(save);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Disk is full.");
  });

  it("Place the hours", async () => {
    const placeStoreHours = vi.fn().mockRejectedValue(new Error("Database busy."));
    const dialog = await open({ placeStoreHours }, { kind: "place", group: "acct|2026-09-14|2026-09-24" });
    const place = await within(dialog).findByRole("button", { name: "Place the hours" });
    await waitFor(() => expect(place).toBeEnabled());
    await userEvent.setup().click(place);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Database busy.");
  });

  it("How it starts: Reset", async () => {
    const resetLaunchProgram = vi.fn().mockRejectedValue(new Error("Config is read-only."));
    const dialog = await open({ resetLaunchProgram }, { kind: "how", appid: "1145360", name: "Hades" });
    const reset = await within(dialog).findByRole("button", { name: /Reset|Use what Moth found/ });
    await userEvent.setup().click(reset);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Config is read-only.");
  });
});
