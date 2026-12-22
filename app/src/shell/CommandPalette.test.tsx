import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { CommandPalette } from "./CommandPalette";
import { ShellProvider } from "./ShellProvider";
import { useShell, type ShellApi } from "./context";
import { VIEW_KEYS, cachedView, rememberView } from "./viewCache";

function Harness({ onShell }: { onShell: (s: ShellApi) => void }) {
  const shell = useShell();
  onShell(shell);
  return shell.palette.open ? <CommandPalette /> : null;
}

function mount(overrides: Partial<MothApi> = {}) {
  const base = fixtureApi();
  const api: MothApi = { ...base, ...overrides };
  let shell!: ShellApi;
  const view = render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider>
          <Harness onShell={(s) => (shell = s)} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return { ...view, api, shell: () => shell };
}

describe("CommandPalette (G7)", () => {
  it("uses the cached library instead of reading it on every open", async () => {
    const base = fixtureApi();
    const getLibraryView = vi.fn(() => base.getLibraryView());
    const { shell } = mount({ getLibraryView });

    act(() => shell().palette.show());
    const dialog = await screen.findByRole("dialog", { name: "Search and commands" });
    await waitFor(() => expect(getLibraryView).toHaveBeenCalledTimes(1));

    act(() => shell().palette.hide());
    act(() => shell().palette.show());
    expect(await screen.findByRole("dialog", { name: "Search and commands" })).toBeInTheDocument();
    expect(dialog).not.toBeInTheDocument();
    expect(getLibraryView).toHaveBeenCalledTimes(1);
  });

  it("reads straight from an already cached library without calling getLibraryView", async () => {
    const base = fixtureApi();
    const lib = await base.getLibraryView();
    const getLibraryView = vi.fn(() => base.getLibraryView());
    const { api, shell } = mount({ getLibraryView });
    rememberView(api, VIEW_KEYS.library, lib);

    const user = userEvent.setup();
    act(() => shell().palette.show());
    const dialog = await screen.findByRole("dialog", { name: "Search and commands" });
    const tile = lib.tiles.find((t) => !t.hidden && !t.not_game && !t.wishlist)!;
    await user.type(within(dialog).getByRole("combobox"), tile.name);
    expect(await within(dialog).findByRole("option", { name: new RegExp(`Open ${tile.name}`) })).toBeInTheDocument();
    expect(getLibraryView).not.toHaveBeenCalled();
  });

  it("offers Play, Queue and Log play for the chosen game", async () => {
    const base = fixtureApi();
    const lib = await base.getLibraryView();
    const tile = lib.tiles.find((t) => !t.hidden && !t.not_game && !t.wishlist && t.up_next === null)!;
    const play = vi.fn((appid: string, confirmed?: boolean) => base.play(appid, confirmed));
    const setUpNext = vi.fn((appid: string, on: boolean) => base.setUpNext(appid, on));
    const { api, shell } = mount({ play, setUpNext });
    rememberView(api, VIEW_KEYS.library, lib);

    const user = userEvent.setup();

    act(() => shell().palette.show());
    let dialog = await screen.findByRole("dialog", { name: "Search and commands" });
    await user.type(within(dialog).getByRole("combobox"), tile.name);
    await user.click(await within(dialog).findByRole("button", { name: "Play" }));
    expect(play).toHaveBeenCalledWith(tile.appid, undefined);
    expect(shell().palette.open).toBe(false);

    act(() => shell().palette.show());
    dialog = await screen.findByRole("dialog", { name: "Search and commands" });
    await user.type(within(dialog).getByRole("combobox"), tile.name);
    await user.click(await within(dialog).findByRole("button", { name: "Queue" }));
    await waitFor(() => expect(setUpNext).toHaveBeenCalledWith(tile.appid, true));
    expect(shell().palette.open).toBe(false);
    expect(cachedView<typeof lib>(api, VIEW_KEYS.library)?.view.tiles.find((t) => t.appid === tile.appid)?.up_next).not.toBeNull();

    act(() => shell().palette.show());
    dialog = await screen.findByRole("dialog", { name: "Search and commands" });
    await user.type(within(dialog).getByRole("combobox"), tile.name);
    await user.click(await within(dialog).findByRole("button", { name: "Log play" }));
    expect(shell().dialog).toEqual({ kind: "log", appid: tile.appid });
    expect(shell().palette.open).toBe(false);
  });

  it("hides Play, Queue and Log play for a wishlist game", async () => {
    const base = fixtureApi();
    const lib = await base.getLibraryView();
    const wish = lib.tiles.find((t) => !t.hidden && !t.not_game && t.wishlist);
    if (!wish) throw new Error("fixture has no wishlist game");
    const { api, shell } = mount();
    rememberView(api, VIEW_KEYS.library, lib);

    const user = userEvent.setup();
    act(() => shell().palette.show());
    const dialog = await screen.findByRole("dialog", { name: "Search and commands" });
    await user.type(within(dialog).getByRole("combobox"), wish.name);
    expect(await within(dialog).findByRole("option", { name: new RegExp(`Open ${wish.name}`) })).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Play" })).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Queue" })).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Log play" })).toBeNull();
  });

  it("refetches the library when shell revision moves past the cached copy", async () => {
    const base = fixtureApi();
    const lib = await base.getLibraryView();
    const getLibraryView = vi.fn(() => base.getLibraryView());
    const { api, shell } = mount({ getLibraryView });
    rememberView(api, VIEW_KEYS.library, lib, undefined, 0);

    act(() => shell().bumpRevision());
    act(() => shell().palette.show());
    await screen.findByRole("dialog", { name: "Search and commands" });
    await waitFor(() => expect(getLibraryView).toHaveBeenCalledTimes(1));

    act(() => shell().palette.hide());
    act(() => shell().palette.show());
    await screen.findByRole("dialog", { name: "Search and commands" });
    expect(getLibraryView).toHaveBeenCalledTimes(1);
  });
});
