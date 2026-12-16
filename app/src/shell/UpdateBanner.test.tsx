import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import type { UpdateView } from "../bindings/UpdateView";
import { renderApp } from "../testApp";

const notes: ReleaseNotes = { version: "0.2.0", date: "2026-11-01", summary: "Fixes and a new look.", changes: ["Faster start.", "Fewer crashes."] };
const base: UpdateView = {
  status: "available",
  current: "0.1.0",
  latest: "0.2.0",
  title: "Moth 0.2.0 is available",
  sub: "Read what changed, then update.",
  check_label: "Look for updates",
  install_label: "Update",
  notes,
  notes_heading: "What's new",
  auto_check: true,
  count_me: true,
  count_note_seen: true,
  auto_check_label: "Look for updates automatically",
  auto_check_sub: "Once a day.",
  checked_line: "Looked for updates today, 09:12",
  inbox: null,
  sync_strip: null,
};

describe("Updates", () => {
  it("shows the changelog once after an update and records that it was seen", async () => {
    const user = userEvent.setup();
    const dismissWhatsNew = vi.fn(() => Promise.resolve());
    renderApp("tonight", { getWhatsNew: () => Promise.resolve(notes), dismissWhatsNew });
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Fewer crashes.")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(dismissWhatsNew).toHaveBeenCalledTimes(1);
  });

  it("says once at start that a Windows update worked", async () => {
    const takeUpdateNotice = vi.fn(() => Promise.resolve({ text: "Moth updated to 0.2.0.", retry: false }));
    renderApp("tonight", { takeUpdateNotice });
    expect(await screen.findByText("Moth updated to 0.2.0.")).toBeInTheDocument();
    expect(takeUpdateNotice).toHaveBeenCalledTimes(1);
  });

  it("after a failed Windows update the start toast offers Update, which opens Help & about", async () => {
    const user = userEvent.setup();
    renderApp("tonight", { takeUpdateNotice: () => Promise.resolve({ text: "Moth 0.2.0 didn't install. Press Update to try again.", retry: true }), getUpdateView: () => Promise.resolve(base) });
    const text = await screen.findByText("Moth 0.2.0 didn't install. Press Update to try again.");
    const toast = text.closest(".m-toast") as HTMLElement;
    await user.click(within(toast).getByRole("button", { name: "Update" }));
    await waitFor(() => expect(document.title).toMatch(/^Settings/));
  });

  it("toasts when recording the changelog as seen fails", async () => {
    const user = userEvent.setup();
    renderApp("tonight", { getWhatsNew: () => Promise.resolve(notes), dismissWhatsNew: () => Promise.reject(new Error("Could not save.")) });
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(await screen.findByText("Could not save.")).toBeInTheDocument();
  });

  it("Update in Settings shows what changed first, installs only on confirm, and Not now installs nothing", async () => {
    const user = userEvent.setup();
    const installUpdate = vi.fn(() => Promise.resolve({ toast: "Updated. Restart Moth to use the new version.", quitting: false, restart_pending: true }));
    renderApp("settings", { getUpdateView: () => Promise.resolve({ ...base, status: "available" }), installUpdate });
    await user.click(await screen.findByRole("button", { name: /Help & about/ }));
    const update = (await screen.findByRole("button", { name: "Look for updates" })).closest("[data-row='update']") as HTMLElement;
    await user.click(within(update).getByRole("button", { name: "Update" }));
    let dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Faster start.")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Not now" }));
    expect(installUpdate).not.toHaveBeenCalled();
    await user.click(within(update).getByRole("button", { name: "Update" }));
    dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Update" }));
    await waitFor(() => expect(installUpdate).toHaveBeenCalledTimes(1));
  });

  it("the by-itself switch saves the device-only setting", async () => {
    const user = userEvent.setup();
    const setSetting = vi.fn(() => Promise.resolve({ message: "Saved.", settings: undefined }));
    renderApp("settings", { getUpdateView: () => Promise.resolve({ ...base, status: "up_to_date", install_label: null, notes: null }), setSetting: setSetting as never });
    await user.click(await screen.findByRole("button", { name: /Help & about/ }));
    expect((await screen.findAllByTestId("device-chip"))[0]).toHaveTextContent("This device only");
    await user.click(await screen.findByRole("switch", { name: "Look for updates automatically" }));
    expect(setSetting).toHaveBeenCalledWith("check_for_updates", "off");
  });

  it("the sync strip on the older device names the newer one and offers Update Moth", async () => {
    const sync_strip = { text: "Update Moth to keep syncing with Steam Deck", sub: "Nothing is lost.", action: "Update Moth", update_here: true };
    renderApp("tonight", { getUpdateView: () => Promise.resolve({ ...base, sync_strip }) });
    const strip = await screen.findByTestId("sync-strip");
    expect(strip).toHaveTextContent("Update Moth to keep syncing with Steam Deck");
    expect(within(strip).getByRole("button", { name: "Update Moth" })).toBeInTheDocument();
  });

  it("the sync strip on the newer device names the older one and has no button", async () => {
    const sync_strip = { text: "Steam Deck needs an update", sub: "Update Moth on that device to keep syncing with it.", action: null, update_here: false };
    renderApp("tonight", { getUpdateView: () => Promise.resolve({ ...base, sync_strip }) });
    const strip = await screen.findByTestId("sync-strip");
    expect(strip).toHaveTextContent("Steam Deck needs an update");
    expect(within(strip).queryByRole("button")).toBeNull();
  });
});
