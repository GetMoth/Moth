import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { unavailableApi } from "../../api/unavailable";
import type { MothApi } from "../../api/MothApi";
import type { CheckView } from "../../bindings/CheckView";
import { ToastProvider } from "../../components/Toast";
import { setUiCopy } from "../../i18n/t";
import { CheckDevice } from "./CheckDevice";

const view: CheckView = {
  title: "Test this device",
  intro: "Tests your data, sign-ins, sync and recording.",
  run_cta: "Run test",
  online_cta: "Test stores too",
  running: "Testing…",
  busy: "",
  none_yet: "",
  summary: "2026-12-05 21:00 · OK: 1 · Warning: 1 · Failed: 1",
  last: {
    at: "2026-12-05 21:00",
    online: false,
    pass: 1,
    warn: 1,
    fail: 1,
    groups: [
      {
        id: "core",
        title: "Core",
        lines: [
          { id: "a", label: "Database opens", status: "pass", reason: "opened and readable" },
          { id: "b", label: "Database integrity", status: "warn", reason: "the database didn't answer" },
          { id: "c", label: "Free disk", status: "fail", reason: "40 MB free" },
        ],
      },
    ],
  },
};

async function mount() {
  const api = { ...unavailableApi, getSelfCheckView: () => Promise.resolve(view) } as unknown as MothApi;
  await act(async () => {
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <CheckDevice />
        </ToastProvider>
      </ApiContext.Provider>,
    );
  });
}

const mark = (line: string) => document.querySelector(`[data-check-line="${line}"] > .st-note`)?.textContent;

afterEach(() => setUiCopy({}));

describe("Test this device", () => {
  it("names a warn line Warning, beside OK and Failed", async () => {
    await mount();
    expect(screen.getByText("Test this device")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Run test" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Test stores too" })).toBeInTheDocument();
    expect([mark("a"), mark("b"), mark("c")]).toEqual(["OK", "Warning", "Failed"]);
  });

  it("takes the marks from the chosen language", async () => {
    setUiCopy({ OK: "OK", Warning: "Warnung", Failed: "Fehlgeschlagen" }, "de");
    await mount();
    expect([mark("a"), mark("b"), mark("c")]).toEqual(["OK", "Warnung", "Fehlgeschlagen"]);
  });
});
