import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { Evenings } from "./Evenings";

function host(api: MothApi, toast: (m: string) => void, children: React.ReactNode) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
}

describe("Evenings stepper", () => {
  it("never asks for hours outside 2..80 even if Rust's flags lag", async () => {
    const user = userEvent.setup();
    const view = await fixtureApi().getFirstRunView();
    const copy = await fixtureApi().getFirstRunCopy();
    const onChange = vi.fn();
    const api = {
      ...fixtureApi(),
      getFirstRunEvenings: () => Promise.resolve({ ...view.evenings, stepper: { ...view.evenings.stepper, can_up: true, can_down: true } }),
    };
    const props = { copy, view, onBack: vi.fn(), onNext: vi.fn(), onSkip: vi.fn(), onChange };
    const { rerender } = host(api, vi.fn(), <Evenings {...props} value={{ hours: 80, weekStart: "monday" }} />);
    await user.click(await screen.findByRole("button", { name: "More hours" }));
    expect(onChange).toHaveBeenLastCalledWith({ hours: 80, weekStart: "monday" });
    rerender(
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <Evenings {...props} value={{ hours: 2, weekStart: "monday" }} />
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>,
    );
    await user.click(screen.getByRole("button", { name: "Fewer hours" }));
    expect(onChange).toHaveBeenLastCalledWith({ hours: 2, weekStart: "monday" });
  });
});
