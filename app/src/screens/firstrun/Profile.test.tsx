import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };
const AT_PROFILE = { getFirstRunStep: () => Promise.resolve({ step: 8, hours_set: false, finished: false }) };

async function open(overrides: Overrides = {}) {
  const view = renderApp("tonight", { ...AT_PROFILE, ...overrides }, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  await within(dialog).findByRole("heading", { name: "Set up your profile" });
  await within(dialog).findByText("English");
  return { ...view, dialog };
}

beforeEach(() => {
  sessionStorage.clear();
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("first run: Profile", () => {
  it("is step 2 of 7 and says where the profile lives and how it syncs", async () => {
    const { dialog } = await open();
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 2 of 7");
    expect(within(dialog).getByText("Only on this computer. You can change it later in Settings.")).toBeInTheDocument();
    expect(dialog.querySelector(".fr-ps-sync")).toHaveTextContent("Already use Moth on another device? Skip this. Your nickname and picture come over when you sync this device with it.");
    expect(within(dialog).getByLabelText("Nickname")).toHaveAttribute("maxLength", "40");
  });

  it("Continue saves the nickname through the Settings name and moves on", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const save = vi.spyOn(api, "setDisplayName");
    const field = within(dialog).getByLabelText("Nickname");
    expect(field).toHaveValue("Mira");
    await user.clear(field);
    await user.type(field, "NightOwl");
    expect(dialog.querySelector(".fr-ps-previewname")).toHaveTextContent("NightOwl");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
    expect(save).toHaveBeenCalledWith("NightOwl", { firstRun: true });
    expect((await api.getSettingsView()).profile.name.value).toBe("NightOwl");
  });

  it("Skip for now writes nothing to the profile, so a synced profile from another device is left alone", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const writes = [vi.spyOn(api, "setDisplayName"), vi.spyOn(api, "chooseAvatar"), vi.spyOn(api, "clearAvatar"), vi.spyOn(api, "setSetting"), vi.spyOn(api, "setHandle")];
    await user.type(within(dialog).getByLabelText("Nickname"), "Typed but skipped");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: "Where do you play?" });
    for (const w of writes) expect(w).not.toHaveBeenCalled();
    expect(sessionStorage.getItem("moth.firstrun.nickname")).toBeNull();
  });

  it("chooses and removes the picture through the Settings picture commands", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const choose = vi.spyOn(api, "chooseAvatar");
    const clear = vi.spyOn(api, "clearAvatar");
    expect(dialog.querySelector(".fr-ps-avatar .ph-camera, .fr-ps-avatar [class*='camera']")).not.toBeNull();
    const [circle, button] = within(dialog).getAllByRole("button", { name: "Choose picture" });
    expect(circle).toHaveClass("fr-ps-avatar");
    await user.click(button!);
    await waitFor(() => expect(dialog.querySelector(".fr-ps-avatar img")).not.toBeNull());
    expect(choose).toHaveBeenCalledWith({ firstRun: true });
    expect(within(dialog).getAllByRole("button", { name: "Change picture" })).toHaveLength(2);
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(dialog.querySelector(".fr-ps-avatar img")).toBeNull());
    expect(clear).toHaveBeenCalledWith({ firstRun: true });
  });

  it("offers the device's language in that language, sets it like Settings does and keeps what was typed", async () => {
    const user = userEvent.setup();
    vi.spyOn(navigator, "language", "get").mockReturnValue("de-DE");
    const reload = vi.fn();
    vi.stubGlobal("location", { ...window.location, reload });
    const { dialog, api } = await open();
    const set = vi.spyOn(api, "setSetting");
    await user.clear(within(dialog).getByLabelText("Nickname"));
    await user.type(within(dialog).getByLabelText("Nickname"), "Nora");
    const strip = dialog.querySelector(".fr-lang-suggest") as HTMLElement;
    expect(strip).toHaveAttribute("lang", "de");
    expect(strip).toHaveTextContent("Dein Gerät ist auf Deutsch eingestellt.");
    await user.click(within(strip).getByRole("button", { name: "Deutsch verwenden" }));
    expect(set).toHaveBeenCalledWith("language", "de");
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(sessionStorage.getItem("moth.firstrun.nickname")).toBe("Nora");
  });

  it("shows no device line when the device speaks English or a language Moth lacks", async () => {
    vi.spyOn(navigator, "language", "get").mockReturnValue("en-GB");
    const first = await open();
    expect(first.dialog.querySelector(".fr-lang-suggest")).toBeNull();
    first.unmount();
    vi.spyOn(navigator, "language", "get").mockReturnValue("xx-YY");
    const second = await open();
    expect(second.dialog.querySelector(".fr-lang-suggest")).toBeNull();
  });

  it("the language button opens the Settings language list and a pick sets the language", async () => {
    const user = userEvent.setup();
    vi.stubGlobal("location", { ...window.location, reload: vi.fn() });
    const { dialog, api } = await open();
    const set = vi.spyOn(api, "setSetting");
    await user.click(within(dialog).getByRole("button", { name: /Language/ }));
    const list = await screen.findByRole("listbox", { name: "Language" });
    await user.click(within(list).getByRole("option", { name: /Deutsch/ }));
    expect(set).toHaveBeenCalledWith("language", "de");
  });

  it("Enter in the field and the controller's Next both save and move on, like Continue", async () => {
    const user = userEvent.setup();
    const first = await open();
    const save = vi.spyOn(first.api, "setDisplayName");
    const field = within(first.dialog).getByLabelText("Nickname");
    await user.clear(field);
    await user.type(field, "Owl{Enter}");
    await within(first.dialog).findByRole("heading", { name: "Where do you play?" });
    expect(save).toHaveBeenCalledWith("Owl", { firstRun: true });
    first.unmount();
    const second = await open();
    const again = vi.spyOn(second.api, "setDisplayName");
    (document.activeElement as HTMLElement | null)?.blur();
    await user.clear(within(second.dialog).getByLabelText("Nickname"));
    await user.type(within(second.dialog).getByLabelText("Nickname"), "Pad");
    (document.activeElement as HTMLElement | null)?.blur();
    await user.keyboard("{PageDown}");
    await within(second.dialog).findByRole("heading", { name: "Where do you play?" });
    expect(again).toHaveBeenCalledWith("Pad", { firstRun: true });
  });

  it("a nickname typed before a language reload comes back", async () => {
    sessionStorage.setItem("moth.firstrun.nickname", "Kept");
    const { dialog } = await open();
    expect(within(dialog).getByLabelText("Nickname")).toHaveValue("Kept");
  });
});
