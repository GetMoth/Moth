// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../api/fixture";
import type { DataChanged } from "../bindings/DataChanged";
import type { LicenceInfo } from "../bindings/LicenceInfo";
import { THEMES } from ".";
import { loadPacks, watchPacks } from "./loadPacks";
import { unregisterPack } from "./packs";

const spec = JSON.stringify({
  id: "testpack",
  effect: "moths",
  dust: "drift",
  glow: "1,2,3",
  speck: "#aabbcc",
  mark: { ramp: [[0, [255, 255, 255]], [1, [0, 0, 0]]], btn: [10, 10, 10] },
  sparks: ["1,2,3"],
  bokeh: ["1,2,3"],
  art: { pairs: [["#111111", "#222222"]], ground: "#000000", faint: "#000000", light: "#ffffff", wing: ["#ffffff", "#eeeeee", "#dddddd"], ink: "#ffffff", flat: "#000000", flatInk: "#ffffff" },
  backdrop: { kind: "aurora" },
});
const MEMBER: LicenceInfo = { kind: "member", holder: "anon", until: "2027-01-01", themes: ["all"], packs: ["testpack"], pack_status: ["ready"] };

afterEach(() => unregisterPack("testpack"));

describe("loadPacks", () => {
  it("asks for the packs a licence carries keys for, not its themes list, so a membership's 'all' works", async () => {
    const themePack = vi.fn((id: string) => Promise.resolve(id === "testpack" ? { css: ".x{}", spec, effect: null } : null));
    await loadPacks({ ...fixtureApi(), listLicences: () => Promise.resolve([MEMBER]), themePack });
    expect(themePack).toHaveBeenCalledWith("testpack");
    expect(themePack).not.toHaveBeenCalledWith("all");
    expect((THEMES as Record<string, unknown>).testpack).toBeDefined();
  });

  it("registers again when the backend says themes changed, and only then", async () => {
    let send: (c: DataChanged) => void = () => {};
    const off = vi.fn();
    const listLicences = vi.fn(() => Promise.resolve([MEMBER]));
    const api = { ...fixtureApi(), listLicences, themePack: () => Promise.resolve({ css: ".x{}", spec, effect: null }), onDataChanged: (cb: (c: DataChanged) => void) => ((send = cb), off) };
    const stop = watchPacks(api);
    send({ areas: ["library"] });
    expect(listLicences).not.toHaveBeenCalled();
    send({ areas: ["settings", "themes"] });
    await vi.waitFor(() => expect((THEMES as Record<string, unknown>).testpack).toBeDefined());
    expect(listLicences).toHaveBeenCalledTimes(1);
    stop();
    expect(off).toHaveBeenCalled();
  });
});
