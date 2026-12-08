import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import type { GameChoice } from "../bindings/GameChoice";
import { ShellProvider } from "../shell/ShellProvider";
import { GamePicker } from "./GamePicker";

const game = (appid: string, name: string): GameChoice => ({ appid, name, default_device: "PC", devices: ["PC"] });
const games = [game("813230", "Animal Well"), game("2379780", "Balatro"), game("504230", "Celeste"), game("1091500", "Cyberpunk 2077")];

function host(onPick: (appid: string) => void, onKey = vi.fn()) {
  render(
    <ApiContext.Provider value={{ ...fixtureApi(), getLibraryView: () => Promise.reject(new Error("no library")) }}>
      <ShellProvider initialScreen="tonight" captureKeys={false}>
        <div onKeyDown={onKey}>
          <GamePicker games={games} value="813230" onPick={onPick} />
        </div>
      </ShellProvider>
    </ApiContext.Provider>,
  );
  return screen.getByRole("combobox", { name: "Game" });
}

describe("GamePicker", () => {
  it("shows the chosen game until you type, then only the games that match", async () => {
    const box = host(vi.fn());
    expect(box).toHaveValue("Animal Well");
    await userEvent.click(box);
    await userEvent.type(box, "cel");
    expect(screen.getAllByRole("option").map((o) => o.querySelector(".m-pal-label")?.textContent)).toEqual(["Celeste"]);
  });

  it("still finds a game with one letter wrong", async () => {
    const box = host(vi.fn());
    await userEvent.click(box);
    await userEvent.type(box, "balarto");
    expect(screen.getByRole("option", { name: /Balatro/ })).toBeInTheDocument();
  });

  it("moves with the arrow keys and picks with Enter", async () => {
    const onPick = vi.fn();
    const box = host(onPick);
    await userEvent.click(box);
    await userEvent.type(box, "c");
    expect(screen.getAllByRole("option")).toHaveLength(2);
    await userEvent.keyboard("{ArrowDown}{Enter}");
    expect(onPick).toHaveBeenCalledWith("1091500");
  });

  it("says when nothing matches", async () => {
    const box = host(vi.fn());
    await userEvent.click(box);
    await userEvent.type(box, "zzzz");
    expect(screen.getByText("No game matches zzzz")).toBeInTheDocument();
  });

  it("Escape clears the search without closing the dialog around it", async () => {
    const onKey = vi.fn();
    const box = host(vi.fn(), onKey);
    await userEvent.click(box);
    await userEvent.type(box, "cel");
    fireEvent.keyDown(box, { key: "Escape" });
    expect(onKey).not.toHaveBeenCalledWith(expect.objectContaining({ key: "Escape" }));
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});
