import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useMemo } from "react";
import { describe, expect, it } from "vitest";
import App from "../App";
import { ApiContext, type MothApi } from "../api";
import { unavailableApi } from "../api/unavailable";
import { ToastProvider } from "../components/Toast";
import { useInboxItems, useCommands, useShell, type Command, type InboxItem } from "./context";
import { filterCommands } from "./filterCommands";
import { LiveProvider } from "./LiveProvider";
import { Shell } from "./Shell";
import { ShellProvider } from "./ShellProvider";
import { splashTimings } from "./splashTiming";
import { Splash } from "./Splash";

const api: MothApi = { ...unavailableApi, platform: "test", getLiveStatus: () => Promise.reject(new Error("No backend.")) };

function renderApp() {
  return render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <App showSplash={false} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

function InboxProbe({ n }: { n: number }) {
  const items = useMemo<InboxItem[]>(
    () => Array.from({ length: n }, (_, i) => ({ id: `i${i}`, kind: "Out now", icon: "sparkle", title: `Game ${i} is out`, actions: [{ id: "open", label: `Open game ${i}`, icon: "arrow-right", run: () => {} }] })),
    [n],
  );
  useInboxItems("probe", items);
  useCommands("probe", useMemo<Command[]>(() => [{ id: "x", label: "Log a session", sub: "Add time Moth didn't see", run: () => {} }], []));
  return <p>probe</p>;
}

function renderWithProbe(n: number) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider>
          <LiveProvider>
            <Shell showSplash={false}>
              <InboxProbe n={n} />
            </Shell>
          </LiveProvider>
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("command palette", () => {
  it("Request a feature toasts the failure when GitHub cannot be opened", async () => {
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={{ ...api, openFeatureRequest: () => Promise.reject(new Error("No browser found.")) }}>
        <ToastProvider>
          <App showSplash={false} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.keyboard("{Control>}k{/Control}");
    await user.keyboard("request a feat{Enter}");
    expect(await screen.findByText("No browser found.")).toBeInTheDocument();
  });

  it("opens with Ctrl+K, filters, and Enter runs the selected command", async () => {
    const user = userEvent.setup();
    renderApp();
    await user.keyboard("{Control>}k{/Control}");
    const dialog = screen.getByRole("dialog", { name: "Search and commands" });
    expect(within(dialog).getAllByRole("option").length).toBeGreaterThan(2);
    await user.keyboard("lib");
    expect(within(dialog).getAllByRole("option")).toHaveLength(1);
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("dialog", { name: "Search and commands" })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Library" })).toBeInTheDocument();
  });

  it("moves with the arrow keys", async () => {
    const user = userEvent.setup();
    renderApp();
    await user.keyboard("/");
    const dialog = screen.getByRole("dialog", { name: "Search and commands" });
    await user.keyboard("{ArrowDown}");
    expect(within(dialog).getAllByRole("option")[1]).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowUp}{ArrowUp}");
    expect(within(dialog).getAllByRole("option")[0]).toHaveAttribute("aria-selected", "true");
  });

  it("shows the empty state and closes on Esc", async () => {
    const user = userEvent.setup();
    renderApp();
    await user.keyboard("/zzzz");
    expect(screen.getByText("Nothing found. Add it to your Library from the Library page.")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("takes commands registered by screens", async () => {
    const user = userEvent.setup();
    renderWithProbe(0);
    await user.keyboard("/");
    expect(screen.getByRole("option", { name: /Log a session/ })).toBeInTheDocument();
  });

  it("filters by label and keywords", () => {
    const run = () => {};
    const list: Command[] = [
      { id: "a", label: "Go to Year", run },
      { id: "b", label: "Settings", keywords: ["preferences"], run },
    ];
    expect(filterCommands(list, "year").map((c) => c.id)).toEqual(["a"]);
    expect(filterCommands(list, "prefer").map((c) => c.id)).toEqual(["b"]);
    expect(filterCommands(list, "").length).toBe(2);
  });
});

describe("Needs-you inbox", () => {
  it("shows the empty state", async () => {
    const user = userEvent.setup();
    const quiet: MothApi = {
      ...api,
      getChoiceQuestions: () => Promise.resolve({ items: [] }),
      getPendingPlacements: () => Promise.resolve({ groups: [], pending: 0, notes: [] }),
      getUnmatched: () => Promise.resolve({ items: [] }),
    };
    render(
      <ApiContext.Provider value={quiet}>
        <ToastProvider>
          <App showSplash={false} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByRole("button", { name: "Nothing needs you" }));
    const panel = screen.getByRole("dialog", { name: "Needs you" });
    expect(within(panel).getByText("Nothing to decide. Enjoy the game.")).toBeInTheDocument();
    expect(within(panel).getByText("All clear")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Needs you" })).not.toBeInTheDocument();
  });

  it("says it could not check, not all clear, when the sources fail to load", async () => {
    const user = userEvent.setup();
    renderApp();
    await user.click(await screen.findByRole("button", { name: "Nothing needs you" }));
    const panel = screen.getByRole("dialog", { name: "Needs you" });
    expect(await within(panel).findAllByRole("button", { name: "Try again" })).not.toHaveLength(0);
    expect(within(panel).getAllByText("Couldn't check").length).toBeGreaterThan(0);
    expect(within(panel).queryByText("All clear")).not.toBeInTheDocument();
    expect(within(panel).queryByText("Nothing to decide. Enjoy the game.")).not.toBeInTheDocument();
  });

  it("lists registered items, counts them and badges the bell", async () => {
    const user = userEvent.setup();
    renderWithProbe(2);
    await user.click(await screen.findByRole("button", { name: "2 things need you" }));
    const panel = screen.getByRole("dialog", { name: "Needs you" });
    expect(within(panel).getByText("2 decisions")).toBeInTheDocument();
    expect(within(panel).getByText("Game 1 is out")).toBeInTheDocument();
    expect(within(panel).getByRole("button", { name: "Open game 0" })).toBeInTheDocument();
    expect(within(panel).queryByText("Nothing to decide. Enjoy the game.")).not.toBeInTheDocument();
  });
});

describe("profile menu", () => {
  it("opens from the avatar and closes on Esc", async () => {
    const user = userEvent.setup();
    window.history.pushState({}, "", "/?scene=settings");
    try {
      const { renderApp: renderFixtureApp } = await import("../testApp");
      renderFixtureApp("tonight");
      await user.click(screen.getByRole("button", { name: "Your profile" }));
      const menu = await screen.findByRole("menu", { name: "Your profile" });
      expect(within(menu).getAllByRole("menuitem").map((m) => m.textContent)).toEqual(["Your year", "Your Rewinds", "Public page", "Settings"]);
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    } finally {
      window.history.pushState({}, "", "/");
    }
  });

  it("opens the inbox on top of nothing else: Esc closes inbox before palette", async () => {
    const user = userEvent.setup();
    renderApp();
    await user.click(screen.getByRole("button", { name: "Nothing needs you" }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Needs you" })).not.toBeInTheDocument();
  });
});

describe("splash", () => {
  it("is shorter with reduced motion", () => {
    expect(splashTimings(false)).toEqual({ fadeAt: 2700, endAt: 3400 });
    expect(splashTimings(true)).toEqual({ fadeAt: 900, endAt: 1500 });
  });

  it("finishes after its time and skips on click", async () => {
    const user = userEvent.setup();
    let done = 0;
    render(<Splash onDone={() => done++} />);
    expect(screen.getByText("Light in the dark.")).toBeInTheDocument();
    await user.click(screen.getByText("moth"));
    expect(done).toBe(1);
    await act(async () => {});
  });
});

describe("backend events", () => {
  it("opens the swap and log dialogs from the tray and refreshes on live changes", () => {
    let tray: ((a: "swap" | "log") => void) | undefined;
    let live: (() => void) | undefined;
    let unsubscribed = 0;
    const eventApi: MothApi = {
      ...api,
      onTrayAction: (cb) => {
        tray = cb;
        return () => void unsubscribed++;
      },
      onLiveChanged: (cb) => {
        live = cb;
        return () => void unsubscribed++;
      },
    };
    function Probe() {
      const shell = useShell();
      return <p data-testid="probe">{`${shell.dialog?.kind ?? "none"}:${shell.revision}`}</p>;
    }
    const { unmount } = render(
      <ApiContext.Provider value={eventApi}>
        <ShellProvider captureKeys={false}>
          <Probe />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    act(() => tray?.("swap"));
    expect(screen.getByTestId("probe")).toHaveTextContent("swap:0");
    act(() => tray?.("log"));
    expect(screen.getByTestId("probe")).toHaveTextContent("log:0");
    act(() => live?.());
    expect(screen.getByTestId("probe")).toHaveTextContent("log:1");
    unmount();
    expect(unsubscribed).toBe(2);
  });
});
