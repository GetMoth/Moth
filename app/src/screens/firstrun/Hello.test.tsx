import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { Hello } from "./Hello";

describe("Hello on a phone (v24 frame 8a)", () => {
  it("opens with pairing: the camera button pairs, the quiet one starts on the phone", async () => {
    const user = userEvent.setup();
    const copy = await fixtureApi().getFirstRunCopy();
    const onPair = vi.fn();
    const onNext = vi.fn();
    render(<Hello copy={copy} phone onPair={onPair} onNext={onNext} />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.pair_title);
    await user.click(screen.getByRole("button", { name: copy.hello.pair_primary }));
    expect(onPair).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: copy.hello.pair_secondary }));
    expect(onNext).toHaveBeenCalledTimes(1);
  });

  it("keeps the usual Hello when it is not a phone", async () => {
    const copy = await fixtureApi().getFirstRunCopy();
    render(<Hello copy={copy} onNext={() => {}} />);
    expect(screen.getByRole("button", { name: copy.hello.primary })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: copy.hello.pair_primary })).not.toBeInTheDocument();
  });
});
