import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { Hello } from "./Hello";

describe("Hello (desktop and Deck; the phone opens on Sync)", () => {
  it("shows the headline and goes on with the one button", async () => {
    const user = userEvent.setup();
    const copy = await fixtureApi().getFirstRunCopy();
    const onNext = vi.fn();
    render(<Hello copy={copy} onNext={onNext} onJoined={vi.fn()} />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.headline_top);
    await user.click(screen.getByRole("button", { name: copy.hello.primary }));
    expect(onNext).toHaveBeenCalledTimes(1);
  });

  it("offers 'I already use Moth', which opens the pairing flow", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const copy = await api.getFirstRunCopy();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight">
            <Hello copy={copy} onNext={vi.fn()} onJoined={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(screen.getByRole("button", { name: "I already use Moth" }));
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });
});
