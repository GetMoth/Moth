import { cleanup, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalStore } from "../../bindings/LocalStore";
import type { StoreLocalRead } from "../../bindings/StoreLocalRead";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp } from "../../testApp";
import { setUiCopy } from "../../i18n/t";
import de from "../../../../moth-core/src/i18n/catalogues/ui/de.json";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };

beforeEach(() => {
  document.documentElement.dataset.motion = "reduce";
});
afterEach(() => {
  cleanup();
  setUiCopy({});
  document.documentElement.removeAttribute("data-motion");
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const none = (store: LocalStore): StoreLocalRead => ({ store, source: "none", games: 0, minutes: null, installed: 0, signed_in: false });

async function open(reads: Partial<Record<LocalStore, StoreLocalRead>>, search = "?firstrun=sources_idle") {
  vi.stubGlobal("location", { ...window.location, search });
  const getStoreLocalRead = vi.fn((store: LocalStore) => Promise.resolve(reads[store] ?? none(store)));
  renderApp("tonight", { getStoreLocalRead }, DUE);
  const dialog = await screen.findByRole("dialog");
  await waitFor(() => expect(dialog.querySelector('[data-store="gog"]')).not.toBeNull());
  return { dialog, getStoreLocalRead };
}

const tile = (dialog: HTMLElement, id: string) => dialog.querySelector<HTMLElement>(`[data-store="${id}"]`)!;

describe("Stores: GOG and Epic tiles fill in from this computer", () => {
  it("an Epic with only installed games shows the count and asks for the sign-in for the whole library", async () => {
    const { dialog, getStoreLocalRead } = await open({ epic: { store: "epic", source: "installed", games: 5, minutes: null, installed: 5, signed_in: false } });
    const epic = tile(dialog, "epic");
    await within(epic).findByText("Sign in to Epic to see your whole library");
    expect(epic.querySelector(".fr-local-fig b")?.textContent).toBe("5");
    expect(epic).toHaveAttribute("data-found");
    expect(within(epic).getByRole("button", { name: "Sign in" })).toBeEnabled();
    expect(within(epic).queryByText(/From /)).not.toBeInTheDocument();
    expect(getStoreLocalRead).toHaveBeenCalledWith("gog");
    expect(getStoreLocalRead).toHaveBeenCalledWith("epic");
  });

  it("a GOG Galaxy read shows the games and hours at once, names Galaxy, and still offers the sign-in", async () => {
    const { dialog } = await open({ gog: { store: "gog", source: "galaxy", games: 86, minutes: BigInt(24_720), installed: 12, signed_in: false } });
    const gog = tile(dialog, "gog");
    await within(gog).findByText("From GOG Galaxy on this computer");
    expect([...gog.querySelectorAll(".fr-local-fig b")].map((b) => b.textContent)).toEqual(["86", "412"]);
    expect(within(gog).getByText("Sign in for your whole library and hours")).toBeInTheDocument();
    expect(within(gog).getByRole("button", { name: "Sign in" })).toBeEnabled();
  });

  it("a Heroic read names Heroic, and a read without hours shows no hours figure", async () => {
    const { dialog } = await open({ epic: { store: "epic", source: "heroic", games: 37, minutes: null, installed: 9, signed_in: false } });
    const epic = tile(dialog, "epic");
    await within(epic).findByText("From Heroic on this computer");
    expect([...epic.querySelectorAll(".fr-local-fig b")].map((b) => b.textContent)).toEqual(["37"]);
  });

  it("nothing found, or a store already signed in, keeps today's tile and its Connect button", async () => {
    const { dialog } = await open({ gog: { store: "gog", source: "galaxy", games: 86, minutes: BigInt(600), installed: 12, signed_in: true } });
    for (const id of ["gog", "epic"]) {
      const el = tile(dialog, id);
      await waitFor(() => expect(within(el).getByRole("button", { name: "Connect" })).toBeInTheDocument());
      expect(el).not.toHaveAttribute("data-found");
      expect(el.querySelector(".fr-store-local")).toBeNull();
    }
  });

  it("the games-found meter counts what this computer found for a store with no sign-in", async () => {
    const { dialog } = await open({ gog: { store: "gog", source: "galaxy", games: 86, minutes: BigInt(24_720), installed: 12, signed_in: false } }, "?firstrun=sources_other_nearby");
    const meter = await waitFor(() => {
      const el = dialog.querySelector<HTMLElement>('[data-testid="games-found"] .fr-meter-legend');
      expect(el?.textContent).toMatch(/GOG 86/);
      return el!;
    });
    expect(meter.textContent).toMatch(/Steam/);
  });

  it("speaks the reader's language: German", async () => {
    setUiCopy(de, "de");
    const { dialog } = await open({ gog: { store: "gog", source: "galaxy", games: 86, minutes: BigInt(24_720), installed: 12, signed_in: false }, epic: { store: "epic", source: "installed", games: 5, minutes: null, installed: 5, signed_in: false } }, "?firstrun=sources_idle&lang=de");
    await within(tile(dialog, "gog")).findByText("Aus GOG Galaxy auf diesem Computer");
    expect(within(tile(dialog, "gog")).getByText("Melde dich an, um deine ganze Bibliothek und deine Stunden zu sehen")).toBeInTheDocument();
    expect(within(tile(dialog, "epic")).getByText("Melde dich bei Epic an, um deine ganze Bibliothek zu sehen")).toBeInTheDocument();
    expect(within(tile(dialog, "epic")).getByRole("button", { name: "Anmelden" })).toBeInTheDocument();
  });
});
