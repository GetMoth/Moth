import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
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

describe("the theme cards", () => {
  it("show each theme with its line and send the picked one", () => {
    const onPick = vi.fn();
    render(<OptionGroupSection group={group} onPick={onPick} onAct={() => {}} />);
    const radios = screen.getAllByRole("radio");
    expect(radios).toHaveLength(2);
    expect(screen.getByRole("radio", { name: /Night/ })).toBeChecked();
    expect(screen.getByText("Black and silver")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("radio", { name: /Void/ }));
    expect(onPick).toHaveBeenCalledWith("theme", "void");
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
      expect(screen.getByText(status)).toBeInTheDocument();
      if (pickable) expect(radio).toBeEnabled();
      else expect(radio).toBeDisabled();
      fireEvent.click(radio);
      expect(onPick).toHaveBeenCalledTimes(pickable ? 1 : 0);
      unmount();
    }
  });

  it("show each theme's still picture, with a lock on it only while the theme is locked or expired", () => {
    const locked = { ...group, rows: group.rows.map((r) => ({ ...r, options: r.options.map((o) => (o.value === "void" ? { ...o, licence: { state: "locked" as const, date: null }, status: "Locked" } : o)) })) };
    const { container } = render(<OptionGroupSection group={locked} onPick={vi.fn()} onAct={() => {}} />);
    const card = (v: string) => container.querySelector(`.st-card[data-card="${v}"]`)!;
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
});
