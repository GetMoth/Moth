import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { SyncContext } from "../../shell/sync";
import { GameSheet } from "./GameSheet";

function Opener({ appid }: { appid: string }) {
  const { openGame } = useShell();
  useEffect(() => openGame(appid), [openGame, appid]);
  return null;
}

function open(appid: string) {
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">
          <SyncContext.Provider value={{ scope: null, progress: null, copy: null, start: () => undefined, cancel: () => undefined }}>
            <Opener appid={appid} />
            <GameSheet />
          </SyncContext.Provider>
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("Wishlist origin", () => {
  it("names the store whose wishlist put a game on the Details tab", async () => {
    open("1145350");
    await userEvent.setup().click(await screen.findByRole("tab", { name: "Details" }));
    expect(screen.getByText("Steam wishlist")).toBeInTheDocument();
  });

  it("says nothing for a game that is not a store wishlist import", async () => {
    open("1030300");
    await userEvent.setup().click(await screen.findByRole("tab", { name: "Details" }));
    expect(screen.queryByText(/wishlist$/)).toBeNull();
  });
});
