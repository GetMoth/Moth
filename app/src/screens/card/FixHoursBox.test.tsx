import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { FixHours } from "../../bindings/FixHours";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { FixHoursBox } from "./FixHoursBox";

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

describe("FixHoursBox", () => {
  it("loads the log view only once A missed session is picked", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const getLogSessionView = vi.fn(api.getLogSessionView.bind(api));
    const fix: FixHours = {
      modes: [
        { id: "before", label: "Hours from before Moth", note: "n1" },
        { id: "session", label: "A missed session", note: "n2" },
      ],
      value: 3,
      step: 0.5,
      can_step_down: true,
      has_adjustment: false,
      tracked_hours: 3,
      note: "",
    };
    host({ ...api, getLogSessionView }, vi.fn(), <FixHoursBox fix={fix} onFix={vi.fn()} appid="1145360" />);
    expect(getLogSessionView).not.toHaveBeenCalled();
    await user.click(screen.getByRole("radio", { name: "A missed session" }));
    await waitFor(() => expect(getLogSessionView).toHaveBeenCalledTimes(1));
  });

  it("offers Played on for a missed session and saves the chosen device", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const logSession = vi.fn(api.logSession.bind(api));
    const fix: FixHours = {
      modes: [{ id: "session", label: "A missed session", note: "n2" }],
      value: 3,
      step: 0.5,
      can_step_down: true,
      has_adjustment: false,
      tracked_hours: 3,
      note: "",
    };
    host({ ...api, logSession }, vi.fn(), <FixHoursBox fix={fix} onFix={vi.fn()} appid="1145360" />);
    const deck = await screen.findByRole("radio", { name: /Steam Deck/ });
    await user.click(deck);
    await user.click(screen.getByRole("button", { name: /Log it/ }));
    await waitFor(() => expect(logSession).toHaveBeenCalledTimes(1));
    expect(logSession.mock.calls[0]?.[0]).toMatchObject({ appid: "1145360", device: "Steam Deck" });
  });
});
