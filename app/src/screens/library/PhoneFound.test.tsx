import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { FoundSheet } from "./PhoneFound";

it("suggests only the apps Android marks as games, and Not games leaves the other apps alone", async () => {
  const api = fixtureApi();
  const view = { ...(await api.getPhoneFound()), available: true };
  const others = view.apps.filter((a) => !a.is_game);
  expect(others.length).toBeGreaterThan(0);
  const dismiss = vi.spyOn(api, "dismissPhoneApps");
  render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={vi.fn()}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <FoundSheet view={view} onClose={vi.fn()} onView={vi.fn()} />
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
  for (const app of others) expect(screen.queryByText(app.label)).toBeNull();
  const first = view.apps.find((a) => a.is_game)!;
  await userEvent.click(screen.getByRole("checkbox", { name: `Add ${first.label}` }));
  await userEvent.click(screen.getByRole("button", { name: "Not games" }));
  expect(dismiss).toHaveBeenCalledWith([first.package]);
});
