import { render } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { RewindScope } from "../../bindings/RewindScope";
import type { RewindView } from "../../bindings/RewindView";
import { ToastProvider } from "../../components/Toast";
import { ShellContext, type ShellApi } from "../../shell/context";
import { RewindActionsContext } from "./actions";
import { ChapterContent } from "./ChapterContent";

const actions = { replay: vi.fn(), next: vi.fn(), support: vi.fn(), replayKey: 0 };

beforeEach(() => vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null));
afterEach(() => {
  vi.restoreAllMocks();
  history.replaceState(null, "", "/");
});

async function view(scope: RewindScope, scene = ""): Promise<RewindView> {
  history.replaceState(null, "", scene ? `/?scene=${scene}` : "/");
  return fixtureApi().getRewindView(scope);
}

function show(v: RewindView, index: number): HTMLElement {
  const wrap = (children: ReactNode) => (
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellContext.Provider value={{ closeRewind: vi.fn(), go: vi.fn() } as unknown as ShellApi}>
          <RewindActionsContext.Provider value={actions}>{children}</RewindActionsContext.Provider>
        </ShellContext.Provider>
      </ToastProvider>
    </ApiContext.Provider>
  );
  return render(wrap(<ChapterContent view={v} chapter={v.chapters[index]!} />)).container;
}

describe("every chapter that plays renders, whatever the scope", () => {
  const cases: Array<[string, RewindScope, string]> = [
    ["year", { kind: "year", year: 2026 }, ""],
    ["month", { kind: "month", year: 2026, month: 8 }, ""],
    ["thin", { kind: "year", year: 2026 }, "rewind-thin"],
    ["sparse", { kind: "year", year: 2026 }, "rewind-sparse"],
  ];
  it.each(cases)("%s", async (_name, scope, scene) => {
    const v = await view(scope, scene);
    expect(v.chapters.length).toBeGreaterThan(0);
    v.chapters.forEach((_c, i) => {
      const root = show(v, i);
      expect(root.textContent?.length).toBeGreaterThan(0);
      expect(root.textContent).not.toContain("!");
      expect(root.querySelectorAll(".rwa-host, canvas[data-fx='dotform']").length).toBeLessThanOrEqual(2);
      root.remove();
    });
    expect(new Set(v.chapters.map((c) => c.id)).size).toBe(v.chapters.length);
  });
});
