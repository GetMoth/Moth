import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import type { SyncProgress } from "../bindings/SyncProgress";
import { useShell } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { SyncContext, type SyncState } from "../shell/sync";
import { PageLoading, REPORT_AFTER_MS, STILL_LOADING_MS, type PageLoadingProps } from "./PageLoading";
import { ToastProvider } from "./Toast";

function DialogProbe() {
  const { dialog } = useShell();
  return <output data-testid="dialog">{dialog ? JSON.stringify(dialog) : ""}</output>;
}

const idle: SyncState = { scope: null, progress: null, copy: null, start: () => undefined, cancel: () => undefined };
const running = (progress: SyncProgress): SyncState => ({ ...idle, scope: "all", progress });
const step = (p: Partial<SyncProgress>): SyncProgress => ({ store: "steam", phase: "library", done: 0, total: 0, text: "", chip: "", line: ["Reading your games"], ...p });

function mount(props: Partial<PageLoadingProps> = {}, sync: SyncState = idle) {
  const ui = (s: SyncState, p: Partial<PageLoadingProps>) => (
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <SyncContext.Provider value={s}>
            <PageLoading page="library" title="Library" {...p} />
            <DialogProbe />
          </SyncContext.Provider>
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>
  );
  const view = render(ui(sync, props));
  return { ...view, update: (s: SyncState, p: Partial<PageLoadingProps> = props) => view.rerender(ui(s, p)) };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("PageLoading", () => {
  it("says what loads, then Still loading after 5 s, then offers a report after 30 s", () => {
    mount();
    expect(screen.getByRole("heading", { name: "Loading your library" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send a report" })).toBeNull();
    act(() => void vi.advanceTimersByTime(STILL_LOADING_MS));
    expect(screen.getByRole("heading", { name: "Still loading" })).toBeInTheDocument();
    expect(screen.getByText("A big library can take a minute the first time.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send a report" })).toBeNull();
    act(() => void vi.advanceTimersByTime(REPORT_AFTER_MS - STILL_LOADING_MS));
    act(() => screen.getByRole("button", { name: "Send a report" }).click());
    expect(JSON.parse(screen.getByTestId("dialog").textContent ?? "")).toEqual({ kind: "send-report", problem: "Loading your library" });
  });

  it("the plan and stats pages say their own words", () => {
    const { update } = mount({ page: "plan", title: "Plan" });
    expect(screen.getByRole("heading", { name: "Loading your plan" })).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(STILL_LOADING_MS));
    expect(screen.getByText("This can take a minute the first time.")).toBeInTheDocument();
    update(idle, { page: "stats", title: "Stats", error: "Disk busy." });
    expect(screen.getByRole("heading", { name: "Your stats didn't load" })).toBeInTheDocument();
  });

  it("a failed load says so with the reason, a grey mark, Retry and a report", () => {
    const onRetry = vi.fn();
    mount({ error: "Moth's data file didn't answer.", onRetry });
    const alert = screen.getByRole("alert");
    expect(alert).toHaveAttribute("data-state", "failed");
    expect(screen.getByRole("heading", { name: "Your library didn't load" })).toBeInTheDocument();
    expect(screen.getByText("Moth's data file didn't answer.")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "Your library didn't load" })).toBeInTheDocument();
    act(() => screen.getByRole("button", { name: "Retry" }).click());
    expect(onRetry).toHaveBeenCalledOnce();
    act(() => screen.getByRole("button", { name: "Send a report" }).click());
    expect(JSON.parse(screen.getByTestId("dialog").textContent ?? "")).toEqual({ kind: "send-report", problem: "Moth's data file didn't answer." });
  });

  it("during an import it shows Rust's line with its numbers set apart; the mark is a progressbar and the counts are not a live region", () => {
    const { update } = mount({}, running(step({ store: "all" })));
    expect(document.querySelector(".ld-stage")).toHaveAttribute("data-state", "import");
    expect(document.querySelector(".ld-page")).not.toHaveAttribute("aria-busy");
    expect(screen.getByRole("heading", { name: "Reading your games" })).toBeInTheDocument();
    update(running(step({ done: 412, line: ["", "412", " games read from Steam"] })));
    expect(screen.getByRole("heading", { name: "412 games read from Steam" })).toBeInTheDocument();
    expect(document.querySelector(".ld-num")).toHaveTextContent("412");
    expect(screen.getByText("Your library opens when the import is done.")).toBeInTheDocument();
    update(running(step({ phase: "art", done: 180, total: 412, line: ["", "180", " / ", "412", " covers stored"] })));
    expect(screen.getByRole("heading", { name: "180 / 412 covers stored" })).toBeInTheDocument();
    expect([...document.querySelectorAll(".ld-num")].map((n) => n.textContent)).toEqual(["180"]);
    expect(document.querySelector(".ld-of")).toHaveTextContent("412");
    const bar = screen.getByRole("progressbar", { name: "Loading your library" });
    expect(bar).toHaveAttribute("aria-valuetext", "180 / 412 covers stored");
    expect(bar).toHaveAttribute("aria-valuenow", "44");
    expect(document.querySelector(".ld-page [role='status']")).toBeNull();
    expect(document.querySelector(".ld-stage [aria-live]")).toBeNull();
    update(idle);
    expect(screen.getByRole("heading", { name: "Loading your library" })).toHaveAttribute("aria-live", "polite");
  });
});
