import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { type ReactNode, useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { MothError } from "../api/errors";
import { CoverBlock } from "../screens/card/CoverBlock";
import { ToastProvider } from "../components/Toast";
import { useShell } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { Dialogs } from "./Dialogs";

function Opener() {
  const { openDialog } = useShell();
  useEffect(() => openDialog({ kind: "art", appid: "1" }), [openDialog]);
  return null;
}

function renderWith(api: MothApi, child: ReactNode = <Opener />) {
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">
          {child}
          <Dialogs />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

function setup(withDialog: boolean) {
  const base = fixtureApi();
  const api: MothApi = { ...base, chooseCover: vi.fn(base.chooseCover.bind(base)), changeCover: vi.fn(base.changeCover.bind(base)), removeCustomCover: vi.fn(base.removeCustomCover.bind(base)) };
  renderWith(api, withDialog ? <Opener /> : <CoverBlock appid="1" name="Hades" />);
  return api;
}

describe("Change cover", () => {
  it("the search dialog says what was sent and picking a result sends only its number", async () => {
    const user = userEvent.setup();
    const api = setup(true);
    expect(await screen.findByText(/Only the game's name was sent./)).toBeTruthy();
    await user.click(await screen.findByRole("button", { name: /Result 2/ }));
    expect(api.chooseCover).toHaveBeenCalledWith("1", "lutris", 1);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("the SteamGridDB tab shows only with a saved key and searches there", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api: MothApi = { ...base, getSgdbKeySaved: () => Promise.resolve(true), chooseCover: vi.fn(base.chooseCover.bind(base)), searchSgdbCoverOptions: vi.fn(base.searchSgdbCoverOptions.bind(base)) };
    renderWith(api);
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect(await screen.findByText(/Searching sent the game's name and your key to steamgriddb.com/)).toBeTruthy();
    expect(api.searchSgdbCoverOptions).toHaveBeenCalledWith("1");
    await user.click(await screen.findByRole("button", { name: /Hades II/ }));
    expect(api.chooseCover).toHaveBeenCalledWith("1", "sgdb", 1);
  });

  it("switching tabs back does not search again, and each SteamGridDB option has its own label", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api: MothApi = { ...base, getSgdbKeySaved: () => Promise.resolve(true), searchCoverOptions: vi.fn(base.searchCoverOptions.bind(base)), searchSgdbCoverOptions: vi.fn(base.searchSgdbCoverOptions.bind(base)) };
    renderWith(api);
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect(await screen.findByRole("button", { name: /Option 1, Hades,/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Option 2, Hades II/ })).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "lutris.net" }));
    await user.click(screen.getByRole("tab", { name: "SteamGridDB" }));
    expect(api.searchSgdbCoverOptions).toHaveBeenCalledTimes(1);
    expect(api.searchCoverOptions).toHaveBeenCalledTimes(1);
  });

  it("a locked keychain shows no tab, and a failed or empty SteamGridDB search says so", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const locked = vi.fn(() => Promise.reject(new Error("The keychain is locked.")));
    renderWith({ ...base, getSgdbKeySaved: locked });
    await screen.findByText(/Only the game's name was sent/);
    await waitFor(() => expect(locked).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole("tab")).toBeNull();
    cleanup();
    renderWith({ ...base, getSgdbKeySaved: () => Promise.resolve(true), searchSgdbCoverOptions: () => Promise.reject(new Error("Couldn't reach SteamGridDB.")) });
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Couldn't reach SteamGridDB.");
    cleanup();
    const empty = { title: "Choose a cover", body: "b", empty_text: "SteamGridDB has no cover here.", query: "", options: [] };
    renderWith({ ...base, getSgdbKeySaved: () => Promise.resolve(true), searchSgdbCoverOptions: () => Promise.resolve(empty) });
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect(await screen.findByText("SteamGridDB has no cover here.")).toBeTruthy();
  });

  it("a slow lutris.net answer arriving after the tab switch does not replace the SteamGridDB view", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let release: () => void = () => undefined;
    const slow = new Promise<void>((r) => {
      release = r;
    });
    renderWith({ ...base, getSgdbKeySaved: () => Promise.resolve(true), searchCoverOptions: () => slow.then(() => base.searchCoverOptions("1")) });
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect(await screen.findByRole("button", { name: /Option 1, Hades,/ })).toBeTruthy();
    release();
    await slow;
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByText(/Result 1/)).toBeNull();
    expect(screen.getByRole("button", { name: /Option 1, Hades,/ })).toBeTruthy();
  });

  it("without a saved key there is no tab", async () => {
    setup(true);
    await screen.findByText(/Only the game's name was sent/);
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole("tab")).toBeNull();
  });

  it("a pick after lutris, SteamGridDB and lutris again chooses the lutris picture", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api: MothApi = { ...base, getSgdbKeySaved: () => Promise.resolve(true), chooseCover: vi.fn(base.chooseCover.bind(base)) };
    renderWith(api);
    await screen.findByRole("button", { name: /Result 1/ });
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    await screen.findByRole("button", { name: /Option 1, Hades,/ });
    await user.click(screen.getByRole("tab", { name: "lutris.net" }));
    await user.click(await screen.findByRole("button", { name: /Option 1, Result 1/ }));
    expect(api.chooseCover).toHaveBeenCalledWith("1", "lutris", 0);
  });

  it("a failed search is asked again when the tab is visited again", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let release: () => void = () => undefined;
    const search = vi
      .fn(base.searchSgdbCoverOptions.bind(base))
      .mockRejectedValueOnce(new Error("Couldn't reach SteamGridDB."))
      .mockImplementationOnce(async (appid: string) => {
        await new Promise<void>((done) => {
          release = done;
        });
        return base.searchSgdbCoverOptions(appid);
      });
    renderWith({ ...base, getSgdbKeySaved: () => Promise.resolve(true), searchSgdbCoverOptions: search });
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Couldn't reach SteamGridDB.");
    await user.click(screen.getByRole("tab", { name: "lutris.net" }));
    await user.click(screen.getByRole("tab", { name: "SteamGridDB" }));
    expect(await screen.findByText("Searching…")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(search).toHaveBeenCalledTimes(2);
    release();
    expect(await screen.findByRole("button", { name: /Option 1, Hades,/ })).toBeTruthy();
  });

  it("Search again repeats a failed search inside the dialog", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const search = vi.fn(base.searchCoverOptions.bind(base)).mockRejectedValueOnce(new Error("Couldn't reach lutris.net."));
    renderWith({ ...base, searchCoverOptions: search });
    expect((await screen.findByRole("alert")).textContent).toContain("Couldn't reach lutris.net.");
    await user.click(screen.getByRole("button", { name: "Search again" }));
    expect(await screen.findByRole("button", { name: /Result 1/ })).toBeTruthy();
    expect(search).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a picture that is Picture unavailable offers Search again", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const search = vi.fn(base.searchCoverOptions.bind(base));
    const chooseCover = vi.fn(() => Promise.reject(new MothError({ code: "picture_gone", message: "Picture unavailable. Search again." })));
    renderWith({ ...base, searchCoverOptions: search, chooseCover });
    await user.click(await screen.findByRole("button", { name: /Result 2/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("Picture unavailable");
    await user.click(screen.getByRole("button", { name: "Search again" }));
    expect(await screen.findByRole("button", { name: /Result 2/ })).toBeTruthy();
    expect(search).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a picture gone on lutris.net does not show its alert or Search again on the SteamGridDB tab", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const chooseCover = vi.fn(() => Promise.reject(new MothError({ code: "picture_gone", message: "Picture unavailable. Search again." })));
    const sgdb = vi.fn(base.searchSgdbCoverOptions.bind(base));
    renderWith({ ...base, getSgdbKeySaved: () => Promise.resolve(true), chooseCover, searchSgdbCoverOptions: sgdb });
    await user.click(await screen.findByRole("button", { name: /Result 2/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("Picture unavailable");
    await user.click(await screen.findByRole("tab", { name: "SteamGridDB" }));
    expect(await screen.findByRole("button", { name: /Option 1, Hades,/ })).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("button", { name: "Search again" })).toBeNull();
    expect(sgdb).toHaveBeenCalledTimes(1);
  });

  it("two quick clicks on a result choose the cover once", async () => {
    const user = userEvent.setup();
    const api = setup(true);
    let release: () => void = () => undefined;
    const real = vi.mocked(api.chooseCover).getMockImplementation();
    vi.mocked(api.chooseCover).mockImplementationOnce(async (...a) => {
      await new Promise<void>((done) => {
        release = done;
      });
      if (!real) throw new Error("no implementation");
      return real(...a);
    });
    const hit = await screen.findByRole("button", { name: /Result 2/ });
    await user.click(hit);
    await user.click(hit);
    expect(api.chooseCover).toHaveBeenCalledTimes(1);
    release();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.chooseCover).toHaveBeenCalledTimes(1);
  });

  it("the Cover block offers Remove only once a custom cover exists, and asks Rust to open the file dialog", async () => {
    const user = userEvent.setup();
    const api = setup(false);
    expect(await screen.findByText("From Steam.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More cover options" }));
    expect(screen.queryByRole("menuitem", { name: "Remove custom cover" })).toBeNull();
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Change cover" }));
    expect(api.changeCover).toHaveBeenCalledWith("1");
    expect(await screen.findByText("Your own picture.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "More cover options" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove custom cover" }));
    expect(api.removeCustomCover).toHaveBeenCalledWith("1");
    await waitFor(() => expect(screen.queryByText("Your own picture.")).toBeNull());
  });

  it("a closed file dialog changes nothing and shows no toast", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api: MothApi = { ...base, changeCover: vi.fn(() => Promise.resolve(null)) };
    renderWith(api, <CoverBlock appid="1" name="Hades" />);
    await user.click(await screen.findByRole("button", { name: "Change cover" }));
    expect(api.changeCover).toHaveBeenCalled();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByText("Your own picture.")).toBeNull();
  });

  it("lets the person edit the search query, shows 6 skeletons while loading, and offers Choose picture…", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let release: () => void = () => undefined;
    const search = vi
      .fn(base.searchCoverOptions.bind(base))
      .mockImplementationOnce(async (appid: string, query?: string) => {
        await new Promise<void>((done) => {
          release = done;
        });
        return base.searchCoverOptions(appid, query);
      });
    const changeCover = vi.fn(base.changeCover.bind(base));
    renderWith({ ...base, searchCoverOptions: search, changeCover });
    expect(document.querySelectorAll(".dg-cover-skel").length).toBe(6);
    release();
    const input = await screen.findByLabelText("Game name");
    expect((input as HTMLInputElement).value).toBe("1");
    await user.clear(input);
    await user.type(input, "Hades Deluxe");
    await user.click(screen.getByRole("button", { name: "Search" }));
    await waitFor(() => expect(search).toHaveBeenLastCalledWith("1", "Hades Deluxe"));
    await user.click(screen.getByRole("button", { name: "Choose picture…" }));
    expect(changeCover).toHaveBeenCalledWith("1");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});
