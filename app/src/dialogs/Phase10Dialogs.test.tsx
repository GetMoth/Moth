import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderApp } from "../testApp";

afterEach(() => {
  vi.restoreAllMocks();
  window.history.replaceState({}, "", "/");
});

const scene = (name: string) => window.history.replaceState({}, "", `/?scene=${name}`);

async function openAvatarMenu(user: ReturnType<typeof userEvent.setup>, item: string) {
  await user.click(await screen.findByRole("button", { name: "Your profile" }));
  await user.click(await screen.findByRole("menuitem", { name: item }));
}

describe("support link", () => {
  it("has no Support entry while there is no address", async () => {
    const user = userEvent.setup();
    renderApp("tonight");
    await user.click(await screen.findByRole("button", { name: "Your profile" }));
    const menu = await screen.findByRole("menu", { name: "Your profile" });
    expect(within(menu).queryByRole("menuitem", { name: "Support Moth" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Support Moth" })).toBeNull();
  });
});

describe("public page dialog", () => {
  it("has no Copy link and no banner when public", async () => {
    const user = userEvent.setup();
    renderApp("tonight");
    await openAvatarMenu(user, "Public page");
    const dialog = await screen.findByRole("dialog", { name: "Your public page" });
    expect(within(dialog).queryByText(/Copy link/)).not.toBeInTheDocument();
    expect(within(dialog).getByText("Where your page will live once sync arrives.")).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Make it public" })).not.toBeInTheDocument();
  });

  it("a private page offers Make it public, which turns the public Rewind link on", async () => {
    const user = userEvent.setup();
    scene("public-page-private");
    const { api } = renderApp("tonight");
    const setSetting = vi.spyOn(api, "setSetting");
    await openAvatarMenu(user, "Public page");
    await user.click(await screen.findByRole("button", { name: "Make it public" }));
    expect(setSetting).toHaveBeenCalledWith("public_rewind_link", "on");
  });
});

describe("notification permission", () => {
  it("asks once, then applies the reminder", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("tonight");
    const ask = vi.spyOn(api, "getPermissionView");
    const answer = vi.spyOn(api, "answerNotificationPermission");
    const remind = vi.spyOn(api, "setNightReminder");
    const bell = await screen.findByRole("button", { name: /Remind me .* evening/ });
    await user.click(bell);
    await user.click(await screen.findByRole("button", { name: "Not now" }));
    await waitFor(() => expect(remind).toHaveBeenCalledTimes(1));
    expect(answer).not.toHaveBeenCalled();
    expect(await screen.findByText("Saved. Moth can't notify you until you allow notifications in Settings.")).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: /Remind me .* evening|Reminder on/ }));
    await waitFor(() => expect(remind).toHaveBeenCalledTimes(2));
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("Allow records the answer", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("tonight");
    const answer = vi.spyOn(api, "answerNotificationPermission");
    await user.click(await screen.findByRole("button", { name: /Remind me .* evening/ }));
    await user.click(await screen.findByRole("button", { name: "Allow" }));
    await waitFor(() => expect(answer).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.queryByText(/can't notify you until/)).not.toBeInTheDocument());
  });
});
