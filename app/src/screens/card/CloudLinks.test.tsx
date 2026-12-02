import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { CloudLinks } from "./CloudLinks";

function wrap(api: MothApi, toast: (...args: unknown[]) => void) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <CloudLinks appid="1551360" name="Forza Horizon 5" openAdd={1} />
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
}

describe("Also on (cloud gaming)", () => {
  it("links a game by its pasted link, then plays it there", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const playCloud = vi.fn(api.playCloud);
    const toast = vi.fn();
    wrap({ ...api, playCloud }, toast);
    await user.type(await screen.findByRole("textbox"), "https://example.com/x");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("isn't an Xbox Cloud Gaming or GeForce NOW game link");
    await user.clear(screen.getByRole("textbox"));
    await user.type(screen.getByRole("textbox"), "https://www.xbox.com/en-US/play/launch/forza-horizon-5/9NKX70BBCDRN");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await user.click(await screen.findByRole("button", { name: "Play on Xbox Cloud" }));
    await waitFor(() => expect(playCloud).toHaveBeenCalledWith("1551360", "xbox_cloud"));
    expect(toast).toHaveBeenCalledWith("Linked to Xbox Cloud. Its play counts towards this game.");
  });
});
