import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FillHoursPrompt as Prompt } from "../bindings/FillHoursPrompt";
import { mountPad } from "../pad/padHarness";
import { forgetFocus } from "../shell/focusMemory";
import { ArrivalsDialog } from "./ArrivalsDialog";
import { FillHoursDialog } from "./FillHoursDialog";
import { FinishedWhenDialog } from "./FinishedWhenDialog";

beforeEach(() => {
  forgetFocus();
  document.documentElement.setAttribute("data-input", "pad");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-input");
});

const prompt = (appid: string, name: string, hltb: number | null): Prompt => ({ appid, name, store: "Steam", title: "Finished, with no hours", body: "x", hltb_main: hltb, use_label: null, hint: null });
const hours = (name: string) => screen.getByRole("textbox", { name: `Hours for ${name}` });

describe("grid dialogs on the pad", () => {
  it("A on a row's hours box opens a stepper: plus adds half an hour, Menu is Done, and the box shows the value", async () => {
    const onSave = vi.fn();
    const tv = mountPad(<FillHoursDialog prompts={[prompt("1", "Old Racer", 12), prompt("2", "Dusty Farm", 7.5)]} busy={false} onSave={onSave} onNever={vi.fn()} onLater={vi.fn()} />);
    const box = hours("Old Racer");
    expect(box).toHaveAttribute("inputmode", "none");
    act(() => box.focus());
    tv.press("a");
    const stepper = await screen.findByRole("dialog", { name: "Hours for Old Racer" });
    expect(within(stepper).getByRole("group", { name: "hours" }).querySelector("output")).toHaveTextContent("12h");
    act(() => within(stepper).getByRole("button", { name: "More hours" }).focus());
    tv.press("a");
    tv.press("a");
    expect(within(stepper).getByRole("group", { name: "hours" }).querySelector("output")).toHaveTextContent("13h");
    tv.press("menu");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Hours for Old Racer" })).toBeNull());
    expect(hours("Old Racer")).toHaveValue("13");
    expect(document.activeElement).toBe(hours("Old Racer"));
  });

  it("B closes the stepper and keeps the value", async () => {
    const tv = mountPad(<FillHoursDialog prompts={[prompt("1", "Old Racer", null)]} busy={false} onSave={vi.fn()} onNever={vi.fn()} onLater={vi.fn()} />);
    act(() => hours("Old Racer").focus());
    tv.press("a");
    const stepper = await screen.findByRole("dialog", { name: "Hours for Old Racer" });
    expect(within(stepper).getByRole("group", { name: "hours" }).querySelector("output")).toHaveTextContent("10h");
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Hours for Old Racer" })).toBeNull());
    expect(hours("Old Racer")).toHaveValue("");
  });

  it("a mouse click on the box still just focuses it for typing", () => {
    document.documentElement.setAttribute("data-input", "pointer");
    mountPad(<FillHoursDialog prompts={[prompt("1", "Old Racer", 12)]} busy={false} onSave={vi.fn()} onNever={vi.fn()} onLater={vi.fn()} />);
    act(() => hours("Old Racer").click());
    expect(screen.queryByRole("dialog", { name: "Hours for Old Racer" })).toBeNull();
  });

  it("the arrivals and finished-when buttons answer to A", async () => {
    const onAnswer = vi.fn();
    const tv = mountPad(
      <ArrivalsDialog prompt={{ title: "New in your library", body: "b", later_label: "Later", before_label: "Had before", bought_label: "Bought now" } as never} busy={false} onAnswer={onAnswer} onLater={vi.fn()} />,
    );
    const bought = await screen.findByRole("button", { name: "Bought now" });
    act(() => bought.focus());
    tv.press("a");
    expect(onAnswer).toHaveBeenCalledWith("bought");
  });

  it("Finished now and Finished before Moth are buttons the pad can press", async () => {
    const onChoose = vi.fn();
    const tv = mountPad(<FinishedWhenDialog subject="Pentiment" onChoose={onChoose} onClose={vi.fn()} />);
    const before = await screen.findByRole("button", { name: "Finished before Moth" });
    act(() => before.focus());
    tv.press("a");
    expect(onChoose).toHaveBeenCalledWith(true);
  });
});
