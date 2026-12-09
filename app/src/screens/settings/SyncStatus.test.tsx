import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ShellProvider } from "../../shell/ShellProvider";
import { SyncStatus } from "./SyncStatus";

function setup(scene?: string) {
  window.history.replaceState(null, "", scene ? `/?scene=${scene}` : "/");
  const onBack = vi.fn();
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <ShellProvider initialScreen="settings" captureKeys={false}>
        <SyncStatus onBack={onBack} onPair={() => undefined} />
      </ShellProvider>
    </ApiContext.Provider>,
  );
  return { user: userEvent.setup(), onBack };
}

afterEach(() => window.history.replaceState(null, "", "/"));

describe("SyncStatus", () => {
  it("shows the top line, the ways to sync and the sync code tail, with no device list", async () => {
    const { user, onBack } = setup();
    expect(await screen.findByRole("heading", { name: "All your devices are up to date" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "How devices find each other" })).toBeInTheDocument();
    expect(screen.queryByText("Mira's phone", { selector: ".st-row-label" })).toBeNull();
    expect(screen.getByText("Sync code on this device ends with 00112233")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Settings · Devices" }));
    expect(onBack).toHaveBeenCalled();
  });

  it("names the step that failed on a chip with the plain reason below it", async () => {
    window.history.replaceState(null, "", "/?syncfail=1");
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <SyncStatus onBack={() => undefined} onPair={() => undefined} />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByRole("button", { name: "Sync now" }));
    const list = await screen.findByRole("list", { name: "Sync problems" });
    expect(within(list).getByText("Couldn't send")).toBeInTheDocument();
    expect(within(list).getByText("Your changes couldn't be written. Free some space, or allow Moth to write there.")).toBeInTheDocument();
    expect(within(list).getByText("Couldn't receive")).toBeInTheDocument();
    expect(within(list).getByText("Folder · Mira's phone")).toBeInTheDocument();
    expect(within(list).getByText("The other device's file is damaged.")).toBeInTheDocument();
  });

  it("drops only the network failures when same-network sync is turned off", async () => {
    window.history.replaceState(null, "", "/?syncfail=1");
    const api = fixtureApi();
    const real = api.syncDevicesNow.bind(api);
    api.syncDevicesNow = async () => {
      const outcome = await real();
      const [first, ...rest] = outcome.failures;
      return { ...outcome, failures: [{ ...first!, via: "network" as const, text: "Mira's phone did not answer." }, ...rest] };
    };
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={api}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <SyncStatus onBack={() => undefined} onPair={() => undefined} />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByRole("button", { name: "Sync now" }));
    await screen.findByText("Mira's phone did not answer.");
    await user.click(screen.getByRole("switch", { name: "Same network" }));
    await waitFor(() => expect(screen.queryByText("Mira's phone did not answer.")).toBeNull());
    expect(screen.getByRole("list", { name: "Sync problems" })).toBeInTheDocument();
  });

  it("leaves the decisions to the Needs you bell", async () => {
    setup();
    await screen.findByRole("heading", { name: "All your devices are up to date" });
    expect(screen.queryByRole("region", { name: "Needs your decision" })).toBeNull();
  });

  it("shows a missing folder in place", async () => {
    setup("sync-folder-missing");
    expect(
      await screen.findByText("Sync folder not found", { exact: false }),
    ).toBeInTheDocument();
  });

  it("offers the detected folder when none is set", async () => {
    const { user } = setup("sync-empty");
    await user.click(
      await screen.findByRole("button", { name: "Use ~/Dropbox" }),
    );
    expect(await screen.findByText("~/Dropbox/Moth")).toBeInTheDocument();
  });

  it("changes and stops the shared folder", async () => {
    const base = fixtureApi();
    const pickSyncFolder = vi.fn(base.pickSyncFolder);
    const clearSyncFolder = vi.fn(base.clearSyncFolder);
    const getSyncStatus = vi.fn(base.getSyncStatus);
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={{ ...base, pickSyncFolder, clearSyncFolder, getSyncStatus }}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <SyncStatus onBack={() => undefined} onPair={() => undefined} />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    expect(await screen.findByText("~/Dropbox/Moth")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Change" }));
    expect(pickSyncFolder).toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Stop" }));
    expect(clearSyncFolder).toHaveBeenCalled();
    await waitFor(() => expect(getSyncStatus.mock.calls.length).toBeGreaterThan(2));
  });

  it("turns the same-network way off", async () => {
    const { user } = setup();
    const sw = await screen.findByRole("switch", { name: "Same network" });
    await user.click(sw);
    await waitFor(() =>
      expect(
        screen.getByRole("switch", { name: "Same network" }),
      ).toHaveAttribute("aria-checked", "false"),
    );
  });

  it("a slow older poll never overwrites the answer of a toggle that came after it", async () => {
    const base = fixtureApi();
    const fresh = await base.getSyncStatus();
    let calls = 0;
    let releaseOld: (v: typeof fresh) => void = () => {};
    const api = {
      ...base,
      getSyncStatus: () =>
        calls++ === 0
          ? Promise.resolve(fresh)
          : new Promise<typeof fresh>((res) => (releaseOld = res)),
    };
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      render(
        <ApiContext.Provider value={api}>
          <ShellProvider initialScreen="settings" captureKeys={false}>
            <SyncStatus onBack={() => undefined} onPair={() => undefined} />
          </ShellProvider>
        </ApiContext.Provider>,
      );
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      const sw = await screen.findByRole("switch", { name: "Same network" });
      await vi.advanceTimersByTimeAsync(10_000);
      await user.click(sw);
      await waitFor(() =>
        expect(
          screen.getByRole("switch", { name: "Same network" }),
        ).toHaveAttribute("aria-checked", "false"),
      );
      await act(async () => releaseOld(fresh));
      expect(
        screen.getByRole("switch", { name: "Same network" }),
      ).toHaveAttribute("aria-checked", "false");
    } finally {
      vi.useRealTimers();
    }
  });

  it("a successful poll clears an earlier load error", async () => {
    const base = fixtureApi();
    const fresh = await base.getSyncStatus();
    let calls = 0;
    const api = {
      ...base,
      getSyncStatus: () =>
        calls++ === 0
          ? Promise.reject(new Error("offline"))
          : Promise.resolve(fresh),
    };
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      render(
        <ApiContext.Provider value={api}>
          <ShellProvider initialScreen="settings" captureKeys={false}>
            <SyncStatus onBack={() => undefined} onPair={() => undefined} />
          </ShellProvider>
        </ApiContext.Provider>,
      );
      expect(await screen.findByRole("alert")).toHaveTextContent("offline");
      await vi.advanceTimersByTimeAsync(10_000);
      expect(
        await screen.findByRole("heading", { name: "All your devices are up to date" }),
      ).toBeInTheDocument();
      expect(screen.queryByText("offline")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("SyncStatus races", () => {
  const renderWith = (api: ReturnType<typeof fixtureApi>) => {
    render(
      <ApiContext.Provider value={api}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <SyncStatus onBack={() => undefined} onPair={() => undefined} />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    return userEvent.setup();
  };

  it("Sync now is single-flight", async () => {
    const base = fixtureApi();
    let finish: (
      v: Awaited<ReturnType<typeof base.syncDevicesNow>>,
    ) => void = () => undefined;
    const syncDevicesNow = vi.fn(
      () =>
        new Promise<Awaited<ReturnType<typeof base.syncDevicesNow>>>(
          (r) => (finish = r),
        ),
    );
    const user = renderWith({ ...base, syncDevicesNow });
    const button = await screen.findByRole("button", { name: /Sync now/ });
    await user.click(button);
    await user.click(button);
    expect(syncDevicesNow).toHaveBeenCalledTimes(1);
    await act(async () =>
      finish({ exported: 0, imported: 0, rejected: 0, problems: [], failures: [] }),
    );
    await user.click(button);
    expect(syncDevicesNow).toHaveBeenCalledTimes(2);
  });

  it("a dropped older load does not clear a newer error", async () => {
    const base = fixtureApi();
    const first = await base.getSyncStatus();
    let slow: (v: typeof first) => void = () => undefined;
    let calls = 0;
    const getSyncStatus = vi.fn(() => {
      calls += 1;
      return calls === 2
        ? new Promise<typeof first>((r) => (slow = r))
        : Promise.resolve(first);
    });
    const pickSyncFolder = vi.fn(() => Promise.reject(new Error("no folder")));
    const syncNetworkToggle = vi.fn(() => Promise.resolve(first));
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = renderWith({
        ...base,
        getSyncStatus,
        pickSyncFolder,
        syncNetworkToggle,
      } as typeof base);
      await screen.findByRole("heading", { name: "All your devices are up to date" });
      await act(async () => void vi.advanceTimersByTime(10_000));
      expect(calls).toBe(2);
      await user.click(screen.getByRole("switch"));
      await waitFor(() => expect(syncNetworkToggle).toHaveBeenCalled());
      await user.click(
        screen.getByRole("button", {
          name: first.ways.folder?.change_label ?? "Change",
        }),
      );
      await screen.findByRole("alert");
      await act(async () => slow(first));
      expect(screen.getByRole("alert")).toHaveTextContent("no folder");
    } finally {
      vi.useRealTimers();
    }
  });

  it("a stale failed poll does not raise an error over a newer view", async () => {
    const base = fixtureApi();
    const first = await base.getSyncStatus();
    let rejectSlow: (e: Error) => void = () => undefined;
    let calls = 0;
    const getSyncStatus = vi.fn(() => {
      calls += 1;
      return calls === 1
        ? new Promise<typeof first>((_, rej) => (rejectSlow = rej))
        : Promise.resolve(first);
    });
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      render(
        <ApiContext.Provider value={{ ...base, getSyncStatus }}>
          <ShellProvider initialScreen="settings" captureKeys={false}>
            <SyncStatus onBack={() => undefined} onPair={() => undefined} />
          </ShellProvider>
        </ApiContext.Provider>,
      );
      await act(async () => {
        await vi.advanceTimersByTimeAsync(10_000);
      });
      await screen.findByRole("heading", { name: "All your devices are up to date" });
      await act(async () => rejectSlow(new Error("late failure")));
      expect(screen.queryByRole("alert")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});
