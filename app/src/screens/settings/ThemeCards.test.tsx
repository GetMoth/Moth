import { fireEvent, render as rtlRender, screen } from "@testing-library/react";
import type { ReactElement } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api/context";
import type { MothApi } from "../../api/MothApi";
import type { LicenceInfo } from "../../bindings/LicenceInfo";
import { ToastProvider } from "../../components/Toast";
import type { OptionGroup } from "../../bindings/OptionGroup";
import { applyDisplayPrefs, DEFAULT_PREFS } from "../../shell/prefs";
import { OptionGroupSection } from "./OptionGroups";

const group: OptionGroup = {
  id: "display",
  title: "Display",
  rows: [
    {
      key: "theme",
      label: "Theme",
      sub: "Changes the colours of the whole app.",
      kind: "cards",
      options: [
        { value: "night", label: "Night", on: true, hint: "The default", licence: null, status: null },
        { value: "void", label: "Void", on: false, hint: "Black and silver", licence: null, status: null },
      ],
      inert_note: null,
      alert: null,
      device_only: true,
    },
  ],
};

function fakeApi(held: LicenceInfo[] = []) {
  return {
    listLicences: vi.fn(() => Promise.resolve(held)),
    onDataChanged: vi.fn(() => () => undefined),
    downloadThemePacks: vi.fn(() => Promise.resolve({ added: [], failed: [], message: null })),
    themePack: vi.fn(() => Promise.resolve(null)),
  } as unknown as MothApi;
}

function render(ui: ReactElement, api: MothApi = fakeApi()) {
  return rtlRender(ui, { wrapper: ({ children }) => <ApiContext.Provider value={api}><ToastProvider>{children}</ToastProvider></ApiContext.Provider> });
}

describe("the theme cards", () => {
  it("show every theme as a card in one line, the line under it naming the theme in use or the one pointed at, and send the picked one", () => {
    const onPick = vi.fn();
    render(<OptionGroupSection group={group} onPick={onPick} onAct={() => {}} />);
    expect(document.querySelector(".th-deck")).not.toBeNull();
    const radios = screen.getAllByRole("radio");
    expect(radios).toHaveLength(2);
    expect(screen.getByRole("radio", { name: /Night/ })).toBeChecked();
    expect(screen.getByText("The default")).toBeInTheDocument();
    expect(screen.queryByText("Black and silver")).toBeNull();
    fireEvent.pointerEnter(document.querySelector('.th-cc[data-card="void"]')!);
    expect(screen.getByText("Black and silver")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("radio", { name: /Void/ }));
    expect(onPick).toHaveBeenCalledWith("theme", "void");
  });

  it("play the theme in use, and another while the pointer or focus is on it, and none under reduced motion", () => {
    render(<OptionGroupSection group={group} onPick={() => {}} onAct={() => {}} />);
    const card = (value: string) => document.querySelector(`.th-cc[data-card="${value}"]`) as HTMLElement;
    const playing = (value: string) => !!card(value).querySelector(".st-card-loop");
    expect([playing("night"), playing("void")]).toEqual([true, false]);
    fireEvent.pointerEnter(card("void"));
    expect(playing("void")).toBe(true);
    fireEvent.pointerLeave(card("void"));
    expect(playing("void")).toBe(false);
    fireEvent.focus(screen.getByRole("radio", { name: /Void/ }));
    expect(playing("void")).toBe(true);
    document.documentElement.dataset.motion = "reduce";
    try {
      fireEvent.blur(screen.getByRole("radio", { name: /Void/ }));
      expect([playing("night"), playing("void")]).toEqual([false, false]);
    } finally {
      delete document.documentElement.dataset.motion;
    }
  });

  it("show a paid theme's licence: locked and expired can't be picked, ending can, and each shows its status line", () => {
    const withLicence = (state: string, status: string) => ({
      ...group,
      rows: group.rows.map((r) => ({ ...r, options: r.options.map((o) => (o.value === "void" ? { ...o, licence: { state, date: null }, status } : o)) })),
    });
    for (const [state, status, pickable] of [["locked", "Supporter theme", false], ["expired", "Expired on 8 Nov. Renew to use it again", false], ["ending", "Ends on 22 Nov", true]] as const) {
      const onPick = vi.fn();
      const { unmount } = render(<OptionGroupSection group={withLicence(state, status) as OptionGroup} onPick={onPick} onAct={() => {}} />);
      const radio = screen.getByRole("radio", { name: /Void/ });
      fireEvent.pointerEnter(document.querySelector('.th-cc[data-card="void"]')!);
      expect(screen.getByText(status)).toBeInTheDocument();
      if (pickable) expect(radio).toBeEnabled();
      else expect(radio).toBeDisabled();
      fireEvent.click(radio);
      expect(onPick).toHaveBeenCalledTimes(pickable ? 1 : 0);
      unmount();
    }
  });

  it("show each theme's card picture, with a lock on it only while the theme is locked or expired", () => {
    const locked = { ...group, rows: group.rows.map((r) => ({ ...r, options: r.options.map((o) => (o.value === "void" ? { ...o, licence: { state: "locked" as const, date: null }, status: "Locked" } : o)) })) };
    const { container } = render(<OptionGroupSection group={locked} onPick={vi.fn()} onAct={() => {}} />);
    const card = (v: string) => container.querySelector(`.th-cc[data-card="${v}"]`)!;
    expect(card("night").querySelector(".st-card-prev[data-still] img")?.getAttribute("src")).toMatch(/night.*\.webp/);
    expect(card("void").querySelector(".st-card-prev[data-still] img")?.getAttribute("src")).toMatch(/void.*\.webp/);
    expect(card("night").querySelector(".st-card-lock")).toBeNull();
    expect(card("void").querySelector(".st-card-lock")).not.toBeNull();
  });

  it("mark the page only for a theme other than Night", () => {
    const el = document.createElement("html");
    applyDisplayPrefs({ ...DEFAULT_PREFS, theme: "void" }, el);
    expect(el.getAttribute("data-theme")).toBe("void");
    applyDisplayPrefs(DEFAULT_PREFS, el);
    expect(el.hasAttribute("data-theme")).toBe(false);
  });

  it("say when a held theme's pack can't be used, and fetch it again on request", async () => {
    const api = fakeApi([{ kind: "member", holder: "Mira", until: null, themes: ["all"], packs: ["void"], pack_status: ["unverified"] }]);
    render(<OptionGroupSection group={group} onPick={() => {}} onAct={() => {}} />, api);
    fireEvent.pointerEnter(document.querySelector('.th-cc[data-card="void"]')!);
    expect(await screen.findByText("This theme file couldn't be verified.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Download again" }));
    await vi.waitFor(() => expect(api.downloadThemePacks).toHaveBeenCalled());
  });
});
