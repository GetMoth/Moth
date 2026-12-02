import { fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { OptionRow } from "../../bindings/OptionRow";
import { mountPad } from "../../pad/padHarness";
import { LanguageButton } from "./LanguagePicker";

const choice = (value: string, label: string, on = false) => ({ value, label, on, hint: null, licence: null, status: null });

const ROW: OptionRow = {
  key: "language",
  label: "Language",
  sub: "Menus, dates and numbers.",
  kind: "list",
  options: [choice("en", "English", true), choice("de", "Deutsch"), choice("ja", "日本語"), choice("ar", "العربية")],
  inert_note: null,
  alert: null,
  device_only: true,
};

function open(onPick = vi.fn()) {
  const view = mountPad(<LanguageButton row={ROW} onPick={onPick} />);
  const button = screen.getByRole("button", { name: "Language: English" });
  button.focus();
  fireEvent.click(button);
  return { ...view, onPick, button };
}

describe("LanguagePicker", () => {
  it("the row shows the chosen language and opens the full list with it marked and focused", () => {
    open();
    const rows = within(screen.getByRole("listbox", { name: "Language" })).getAllByRole("option");
    expect(rows.map((r) => r.querySelector(".st-lang-name")?.textContent)).toEqual(["English", "Deutsch", "日本語", "العربية"]);
    expect(rows[0]).toHaveFocus();
    expect(rows[0]).toHaveAttribute("aria-selected", "true");
    expect(rows[2]!.querySelector(".st-lang-name")).toHaveAttribute("lang", "ja");
    expect(rows[3]!.querySelector(".st-lang-name")).toHaveAttribute("dir", "rtl");
  });

  it("each language is also named in the current one", () => {
    open();
    expect(screen.getByRole("option", { name: /Deutsch/ })).toHaveTextContent("German");
    expect(screen.getByRole("option", { name: /^English/ }).querySelector(".st-lang-hint")).toBeNull();
  });

  it("search matches the native name, the name in the current language and the code, ignoring accents", () => {
    open();
    const search = screen.getByRole("searchbox", { name: "Search languages" });
    fireEvent.change(search, { target: { value: "japan" } });
    expect(screen.getAllByRole("option").map((r) => r.getAttribute("aria-selected"))).toHaveLength(1);
    expect(screen.getByRole("option")).toHaveTextContent("日本語");
    fireEvent.change(search, { target: { value: "deu" } });
    expect(screen.getByRole("option")).toHaveTextContent("Deutsch");
    fireEvent.change(search, { target: { value: "AR" } });
    expect(screen.getAllByRole("option").map((r) => r.querySelector(".st-lang-name")?.textContent)).toContain("العربية");
    fireEvent.change(search, { target: { value: "klingon" } });
    expect(screen.queryAllByRole("option")).toHaveLength(0);
    expect(screen.getByText("No language matches “klingon”.")).toBeInTheDocument();
  });

  it("picking another language sends it and closes; picking the current one only closes", () => {
    const { onPick } = open();
    fireEvent.click(screen.getByRole("option", { name: /Deutsch/ }));
    expect(onPick).toHaveBeenCalledWith("language", "de");
    expect(screen.queryByRole("listbox")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Language: English" }));
    fireEvent.click(screen.getByRole("option", { name: /^English/ }));
    expect(onPick).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("on Same as this device the row also names the language it resolved to", () => {
    const row = { ...ROW, options: [{ ...choice("auto", "Same as this device", true), hint: "Deutsch" }, ...ROW.options.map((o) => ({ ...o, on: false }))] };
    mountPad(<LanguageButton row={row} onPick={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Language: Same as this device · Deutsch" }));
    const first = screen.getAllByRole("option")[0]!;
    expect(first).toHaveAttribute("aria-selected", "true");
    expect(first).toHaveTextContent("Deutsch");
  });

  it("Same as this device names the device's language in its own name, even before it's chosen", () => {
    const row = { ...ROW, options: [choice("auto", "Same as this device"), ...ROW.options] };
    const spy = vi.spyOn(navigator, "language", "get").mockReturnValue("de-AT");
    mountPad(<LanguageButton row={row} onPick={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Language: English" }));
    expect(screen.getAllByRole("option")[0]).toHaveTextContent("Deutsch");
    spy.mockRestore();
  });

  it("arrow keys, Home and End move through the list from a desktop keyboard", () => {
    open();
    const list = screen.getByRole("listbox", { name: "Language" });
    const rows = screen.getAllByRole("option");
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(rows[1]).toHaveFocus();
    fireEvent.keyDown(list, { key: "End" });
    expect(rows[3]).toHaveFocus();
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(rows[3]).toHaveFocus();
    fireEvent.keyDown(list, { key: "Home" });
    expect(rows[0]).toHaveFocus();
  });

  it("down moves through the list", () => {
    const { press } = open();
    const rows = screen.getAllByRole("option");
    press("down");
    expect(rows[1]).toHaveFocus();
  });
});
