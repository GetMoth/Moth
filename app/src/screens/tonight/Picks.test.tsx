import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { Picks } from "./Picks";

describe("Picks", () => {
  it("follows the chip the backend reports once the view refreshes", async () => {
    const api = fixtureApi();
    const view = await api.getTonightView();
    const wrap = (chosen: number | null) => (
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <Picks
              picks={{ ...view.picks, chosen }}
              live={false}
              startHere={false}
              onOpen={() => {}}
              onPlay={() => {}}
            />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>
    );
    const { rerender } = render(wrap(null));
    const last = view.picks.slots.length - 1;
    rerender(wrap(last));
    expect(
      screen.getByRole("radio", { name: view.picks.slots[last]!.label }),
    ).toBeChecked();
  });
});
