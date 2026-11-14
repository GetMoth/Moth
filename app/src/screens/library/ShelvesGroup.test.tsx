import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { LibraryTexts } from "../../bindings/LibraryTexts";
import { ShelvesGroup } from "./ShelvesGroup";

const texts = { new_shelf_placeholder: "New shelf", shelf_hint: "hint" } as LibraryTexts;

function setup(onCreate: (name: string) => Promise<boolean>) {
  render(<ShelvesGroup shelves={[]} texts={texts} active={[]} onToggle={() => {}} onCreate={onCreate} onDelete={() => {}} open onFold={() => {}} />);
  return screen.getByRole("textbox", { name: "New shelf name" }) as HTMLInputElement;
}

describe("ShelvesGroup new shelf", () => {
  it("clears the draft only after the shelf was created", async () => {
    let answer: (ok: boolean) => void = () => {};
    const onCreate = vi.fn(() => new Promise<boolean>((r) => (answer = r)));
    const input = setup(onCreate);
    await userEvent.type(input, "Cosy{Enter}");
    expect(onCreate).toHaveBeenCalledWith("Cosy");
    expect(input.value).toBe("Cosy");
    answer(true);
    await waitFor(() => expect(input.value).toBe(""));
  });

  it("keeps the text when creating failed", async () => {
    const onCreate = vi.fn(() => Promise.resolve(false));
    const input = setup(onCreate);
    await userEvent.type(input, "Cosy{Enter}");
    await waitFor(() => expect(onCreate).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 10));
    expect(input.value).toBe("Cosy");
  });

  it("keeps what was typed meanwhile when the earlier shelf is created", async () => {
    let answer: (ok: boolean) => void = () => {};
    const onCreate = vi.fn(() => new Promise<boolean>((r) => (answer = r)));
    const input = setup(onCreate);
    await userEvent.type(input, "Cosy{Enter}");
    await userEvent.type(input, " games");
    answer(true);
    await new Promise((r) => setTimeout(r, 10));
    expect(input.value).toBe("Cosy games");
  });
});
