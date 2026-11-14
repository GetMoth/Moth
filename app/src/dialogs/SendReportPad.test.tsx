import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../api";
import { forgetLastKey } from "../pad/keyboardMemory";
import { forgetFocus } from "../shell/focusMemory";
import { renderTv } from "../screens/tonight/tvHarness";

beforeEach(() => {
  forgetFocus();
  forgetLastKey();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

describe("Send a report on the pad", () => {
  it("Y on the note keyboard types a space and does not save the report", async () => {
    const saveReportToFile = vi.fn(() => Promise.resolve({ path: "x" }));
    const tv = renderTv({ saveReportToFile } as unknown as Partial<MothApi>, "settings");
    await waitFor(() => expect(tv.shell.current).not.toBeNull());
    act(() => tv.shell.current!.openDialog({ kind: "send-report" }));
    const note = await screen.findByLabelText("Note (optional)");
    act(() => note.focus());
    tv.press("a");
    await screen.findByRole("group", { name: "On-screen keyboard" });
    for (const k of ["h", "i"]) act(() => void screen.getByRole("button", { name: k }).click());
    expect(note).toHaveValue("hi");
    tv.press("y");
    expect(note).toHaveValue("hi ");
    await waitFor(() => expect(note).toHaveValue("hi "));
    expect(saveReportToFile).not.toHaveBeenCalled();
  });
});
