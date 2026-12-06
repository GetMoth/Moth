import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DataChanged } from "../../bindings/DataChanged";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";
import { deviceCode } from "./profileDraft";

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
  it("is step 2 of 8 and says where the profile lives and how it syncs", async () => {
    const { dialog } = await open();
    expect(dialog.querySelector(".fr-step-of")).toHaveTextContent("Step 2 of 8");
    expect(within(dialog).getByText("Only on this computer. You can change it later in Settings.")).toBeInTheDocument();
    expect(dialog.querySelector(".fr-ps-sync")).toHaveTextContent("Already use Moth on another device? Skip this. Your display name and picture come over when you sync this device with it.");
    expect(within(dialog).getByLabelText("Display name")).toHaveAttribute("maxLength", "40");
  });

  it("Continue saves the display name through the Settings name and moves on", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const save = vi.spyOn(api, "setDisplayName");
    const field = within(dialog).getByLabelText("Display name");
    expect(field).toHaveValue("Mira");
    await user.clear(field);
    await user.type(field, "NightOwl");
    expect(dialog.querySelector(".fr-ps-previewname")).toHaveTextContent("NightOwl");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    expect(save).toHaveBeenCalledWith("NightOwl", { firstRun: true });
    expect((await api.getSettingsView()).profile.name.value).toBe("NightOwl");
  });

  it("Skip for now writes nothing to the profile, so a synced profile from another device is left alone", async () => {
    const user = userEvent.setup();
    const { dialog, api } = await open();
    const writes = [vi.spyOn(api, "setDisplayName"), vi.spyOn(api, "chooseAvatar"), vi.spyOn(api, "clearAvatar"), vi.spyOn(api, "setSetting"), vi.spyOn(api, "setHandle")];
    await user.type(within(dialog).getByLabelText("Display name"), "Typed but skipped");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    for (const w of writes) expect(w).not.toHaveBeenCalled();
    expect(sessionStorage.getItem("moth.firstrun.name")).toBeNull();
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
    await user.clear(within(dialog).getByLabelText("Display name"));
    await user.type(within(dialog).getByLabelText("Display name"), "Nora");
    const strip = dialog.querySelector(".fr-lang-suggest") as HTMLElement;
    expect(strip).toHaveAttribute("lang", "de");
    expect(strip).toHaveTextContent("Dein Gerät ist auf Deutsch eingestellt.");
    await user.click(within(strip).getByRole("button", { name: "Deutsch verwenden" }));
    expect(set).toHaveBeenCalledWith("language", "de");
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(sessionStorage.getItem("moth.firstrun.name")).toBe("Nora");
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
    const field = within(first.dialog).getByLabelText("Display name");
    await user.clear(field);
    await user.type(field, "Owl{Enter}");
    await within(first.dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    expect(save).toHaveBeenCalledWith("Owl", { firstRun: true });
    first.unmount();
    const second = await open();
    const again = vi.spyOn(second.api, "setDisplayName");
    (document.activeElement as HTMLElement | null)?.blur();
    await user.clear(within(second.dialog).getByLabelText("Display name"));
    await user.type(within(second.dialog).getByLabelText("Display name"), "Pad");
    (document.activeElement as HTMLElement | null)?.blur();
    await user.keyboard("{PageDown}");
    await within(second.dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    expect(again).toHaveBeenCalledWith("Pad", { firstRun: true });
  });

  it("a display name typed before a language reload comes back", async () => {
    sessionStorage.setItem("moth.firstrun.name", "Kept");
    const { dialog } = await open();
    expect(within(dialog).getByLabelText("Display name")).toHaveValue("Kept");
  });

  it("a double Enter or a second Next while saving writes the name once and moves on once", async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((r) => (release = r));
    const user = userEvent.setup();
    const first = await open();
    const real = first.api.setDisplayName.bind(first.api);
    const save = vi.spyOn(first.api, "setDisplayName").mockImplementation(async (...args) => {
      await held;
      return real(...args);
    });
    const step = vi.spyOn(first.api, "setFirstRunStep");
    const field = within(first.dialog).getByLabelText("Display name");
    await user.clear(field);
    await user.type(field, "Owl{Enter}{Enter}");
    release();
    await within(first.dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
    expect(save).toHaveBeenCalledOnce();
    expect(step).toHaveBeenCalledOnce();
  });

  it("a name that arrives by sync fills an untouched field and leaves a typed one alone", async () => {
    const user = userEvent.setup();
    let changed: (c: DataChanged) => void = () => undefined;
    const { dialog, api } = await open({ onDataChanged: (cb) => ((changed = cb), () => undefined) });
    const field = within(dialog).getByLabelText("Display name");
    expect(field).toHaveValue("Mira");
    await api.setDisplayName("Nora");
    act(() => changed({ areas: [] }));
    await waitFor(() => expect(field).toHaveValue("Nora"));
    await user.clear(field);
    await user.type(field, "Typed");
    await api.setDisplayName("Lena");
    act(() => changed({ areas: [] }));
    await waitFor(() => expect(dialog.querySelector(".fr-ps-avatar")).not.toBeNull());
    await new Promise((r) => setTimeout(r, 20));
    expect(field).toHaveValue("Typed");
  });

  it("an empty field takes the page's direction, so an Arabic or Hebrew placeholder reads right to left; a typed name finds its own", async () => {
    const user = userEvent.setup();
    const { dialog } = await open();
    const field = within(dialog).getByLabelText("Display name");
    expect(field).toHaveAttribute("dir", "auto");
    await user.clear(field);
    expect(field).not.toHaveAttribute("dir");
    await user.type(field, "Nora");
    expect(field).toHaveAttribute("dir", "auto");
  });

  it("shows the name error from Rust in the screen", async () => {
    const user = userEvent.setup();
    const { dialog } = await open({ setDisplayName: () => Promise.reject(new Error("Verwende 1 bis 40 Zeichen für deinen Anzeigenamen.")) });
    const field = within(dialog).getByLabelText("Display name");
    await user.clear(field);
    await user.type(field, "Nora");
    await user.click(within(dialog).getByRole("button", { name: /^Continue/ }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Verwende 1 bis 40 Zeichen für deinen Anzeigenamen.");
    await user.click(within(dialog).getByRole("button", { name: "Skip for now" }));
    await within(dialog).findByRole("heading", { name: /^Found your\s*Steam library$/ });
  });

  it("offers no Simplified Chinese to a Traditional Chinese device", async () => {
    vi.spyOn(navigator, "language", "get").mockReturnValue("zh-TW");
    const { dialog } = await open();
    expect(dialog.querySelector(".fr-lang-suggest")).toBeNull();
  });
});

describe("deviceCode", () => {
  it("maps a device locale to Moth's catalogue only when the script matches", () => {
    const cases: [string, string | null][] = [
      ["zh-TW", null],
      ["zh-HK", null],
      ["zh-MO", null],
      ["zh-Hant", null],
      ["zh-Hant-CN", null],
      ["zh_TW", null],
      ["zh", "zh"],
      ["zh-CN", "zh"],
      ["zh-SG", "zh"],
      ["zh-Hans-HK", "zh"],
      ["no", "nb"],
      ["nb-NO", "nb"],
      ["iw-IL", "he"],
      ["in-ID", "id"],
      ["pt-PT", "pt"],
      ["sr-Latn-RS", "sr"],
      ["de-AT", "de"],
      ["not a locale", null],
      ["", null],
    ];
    for (const [tag, code] of cases) expect(deviceCode(tag), tag).toBe(code);
  });
});
