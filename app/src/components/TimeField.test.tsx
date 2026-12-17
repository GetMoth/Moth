import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { setUiCopy } from "../i18n/t";
import { TimeField } from "./TimeField";

const seen: string[] = [];
function Harness({ start }: { start: string }) {
  const [value, setValue] = useState(start);
  return <TimeField label="Started at" value={value} onChange={(v) => (seen.push(v), setValue(v))} />;
}

afterEach(() => {
  seen.length = 0;
  setUiCopy({}, "en");
});

describe("TimeField", () => {
  it("takes numpad digits, changes the time with every key and moves from the hour to the minutes", () => {
    render(<Harness start="20:00" />);
    const hours = screen.getByRole("textbox", { name: "hours" });
    hours.focus();
    fireEvent.keyDown(hours, { key: "9", code: "Numpad9" });
    expect(seen.at(-1)).toBe("21:00");
    const minutes = screen.getByRole("textbox", { name: "minutes" });
    expect(minutes).toHaveFocus();
    fireEvent.keyDown(minutes, { key: "4", code: "Numpad4" });
    expect(seen.at(-1)).toBe("21:04");
    fireEvent.keyDown(minutes, { key: "5", code: "Numpad5" });
    expect(seen.at(-1)).toBe("21:45");
  });

  it("switches AM and PM with one click or the A and P keys, keeping the hour", () => {
    render(<Harness start="09:30" />);
    expect(screen.getByRole("radio", { name: "AM" })).toBeChecked();
    fireEvent.click(screen.getByRole("radio", { name: "PM" }));
    expect(seen.at(-1)).toBe("21:30");
    fireEvent.keyDown(screen.getByRole("textbox", { name: "hours" }), { key: "a" });
    expect(seen.at(-1)).toBe("09:30");
  });

  it("lets you pick the hour and minute from lists, and closes after the minute", () => {
    render(<Harness start="20:00" />);
    fireEvent.click(screen.getByRole("button", { name: "Started at" }));
    fireEvent.click(screen.getByRole("option", { name: "9" }));
    expect(seen.at(-1)).toBe("21:00");
    fireEvent.click(screen.getByRole("option", { name: "45" }));
    expect(seen.at(-1)).toBe("21:45");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("takes the digit a phone keyboard put in at the caret, not the last one in the box", () => {
    setUiCopy({}, "de");
    render(<Harness start="20:00" />);
    const hours = screen.getByRole<HTMLInputElement>("textbox", { name: "hours" });
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(hours, "120");
    hours.setSelectionRange(1, 1);
    fireEvent.input(hours);
    expect(seen.at(-1)).toBe("01:00");
  });

  it("uses 24-hour boxes and no AM/PM in a 24-hour language", () => {
    setUiCopy({}, "de");
    render(<Harness start="09:30" />);
    expect(screen.queryByRole("radio")).toBeNull();
    const hours = screen.getByRole("textbox", { name: "hours" });
    fireEvent.keyDown(hours, { key: "2" });
    fireEvent.keyDown(hours, { key: "2" });
    expect(seen.at(-1)).toBe("22:30");
  });
});
