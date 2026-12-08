import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { Hello } from "./Hello";

describe("Hello (desktop and Deck; the phone opens on Sync)", () => {
  it("shows the headline and goes on with the one button", async () => {
    const user = userEvent.setup();
    const copy = await fixtureApi().getFirstRunCopy();
    const onNext = vi.fn();
    render(<Hello copy={copy} onNext={onNext} />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.headline_top);
    await user.click(screen.getByRole("button", { name: copy.hello.primary }));
    expect(onNext).toHaveBeenCalledTimes(1);
  });
});
