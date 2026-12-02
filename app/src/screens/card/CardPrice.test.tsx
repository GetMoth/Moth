import { render, screen, within } from "@testing-library/react";
import { useEffect } from "react";
import { afterEach, describe, expect, it } from "vitest";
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

function open(appid: string, query = "") {
  window.history.replaceState(null, "", `/${query}`);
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

afterEach(() => window.history.replaceState(null, "", "/"));

describe("Price on the card", () => {
  it("shows a wishlist game's price, its stores and the IsThereAnyDeal credit", async () => {
    open("1145350");
    const price = await screen.findByRole("region", { name: "Price" });
    expect(within(price).getByRole("list", { name: "Prices in every store" })).toBeInTheDocument();
    expect(within(price).getByRole("button", { name: "Prices by IsThereAnyDeal" })).toBeInTheDocument();
  });

  it("shows no price once the game is owned", async () => {
    open("1145360");
    await screen.findByRole("tab", { name: "Overview" });
    expect(screen.queryByRole("region", { name: "Price" })).toBeNull();
  });

  it("offers to turn prices on when they are off", async () => {
    open("1145350", "?prices=off");
    const price = await screen.findByRole("region", { name: "Price" });
    expect(within(price).getByText("Prices are off.")).toBeInTheDocument();
    expect(within(price).getByRole("button", { name: "Turn on prices" })).toBeInTheDocument();
  });
});
