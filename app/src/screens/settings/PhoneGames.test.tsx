import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { PhoneGames } from "./PhoneGames";

describe("PhoneGames", () => {
  it("reads again when the person returns, so Grant disappears once access is allowed", async () => {
    const base = fixtureApi();
    const first = await base.getPhoneGames();
    let access = false;
    const getPhoneGames = () => Promise.resolve({ ...first, usage_access: access });
    render(
      <ApiContext.Provider value={{ ...base, getPhoneGames }}>
        <PhoneGames />
      </ApiContext.Provider>,
    );
    await screen.findByRole("button", { name: "Grant" });
    access = true;
    document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Grant" })).toBeNull());
  });

  it("offers the same-title app, pairs it and shows it paired", async () => {
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <PhoneGames />
      </ApiContext.Provider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Yes, count it" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Remove" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.getByLabelText("Game for Hollow Knight")).toBeTruthy());
  });

  it("keeps the last view when a re-read fails, and the newest read wins", async () => {
    const base = fixtureApi();
    const first = await base.getPhoneGames();
    let calls = 0;
    let slow: (v: typeof first) => void = () => undefined;
    const getPhoneGames = () => {
      calls += 1;
      if (calls === 2) return new Promise<typeof first>((r) => (slow = r));
      if (calls === 3) return Promise.resolve({ ...first, usage_access: true });
      if (calls === 4) return Promise.reject(new Error("gone"));
      return Promise.resolve(first);
    };
    render(
      <ApiContext.Provider value={{ ...base, getPhoneGames }}>
        <PhoneGames />
      </ApiContext.Provider>,
    );
    await screen.findByRole("button", { name: "Grant" });
    document.dispatchEvent(new Event("visibilitychange"));
    document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Grant" })).toBeNull());
    slow({ ...first, usage_access: false });
    await Promise.resolve();
    expect(screen.queryByRole("button", { name: "Grant" })).toBeNull();
    document.dispatchEvent(new Event("visibilitychange"));
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.getByText("Usage access")).toBeInTheDocument();
  });

  it("a Grant chain stamps its read when issued, so a newer visibility read is not overwritten by it", async () => {
    const base = fixtureApi();
    const first = await base.getPhoneGames();
    let calls = 0;
    let slow: (v: typeof first) => void = () => undefined;
    const getPhoneGames = () => {
      calls += 1;
      if (calls === 2) return new Promise<typeof first>((r) => (slow = r));
      if (calls === 3) return Promise.resolve({ ...first, usage_access: true });
      return Promise.resolve({ ...first, usage_access: false });
    };
    render(
      <ApiContext.Provider value={{ ...base, getPhoneGames, openUsageSettings: () => Promise.resolve() }}>
        <PhoneGames />
      </ApiContext.Provider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Grant" }));
    fireEvent.click(await screen.findByRole("button", { name: /Open settings|Open/ }));
    await waitFor(() => expect(calls).toBe(2));
    document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Grant" })).toBeNull());
    slow({ ...first, usage_access: false });
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByRole("button", { name: "Grant" })).toBeNull();
  });
});

describe("PhoneGames scan", () => {
  it("lists installed game apps ticked and adds them in one go", async () => {
    const base = fixtureApi();
    const first = await base.getPhoneGames();
    const added: string[] = [];
    const addGame = (name: string, appid: string | null, to: "library" | "wishlist") => {
      added.push(name);
      return base.addGame(name, appid, to);
    };
    render(
      <ApiContext.Provider value={{ ...base, addGame, getPhoneGames: () => Promise.resolve({ ...first, suggestions: [] }) }}>
        <PhoneGames />
      </ApiContext.Provider>,
    );
    await screen.findByText("Games found on this phone");
    const games = first.apps.filter((a) => a.game).length;
    if (games === 0) return;
    fireEvent.click(screen.getByRole("button", { name: games === 1 ? "Add 1 game" : `Add ${games} games` }));
    await waitFor(() => expect(added.length).toBe(games));
  });
});
