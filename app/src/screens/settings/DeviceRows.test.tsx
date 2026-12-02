import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { useDeviceRows } from "./DeviceRows";

function Rows() {
  const { rows, summary, error } = useDeviceRows({ syncTitle: "Sync", onOpenSync: () => undefined });
  return (
    <>
      {rows}
      {summary}
      {error && <p role="alert">{error}</p>}
    </>
  );
}

function mount(scene?: string, api?: ReturnType<typeof fixtureApi>) {
  window.history.replaceState(null, "", scene ? `/?scene=${scene}` : "/");
  const value = api ?? fixtureApi();
  render(
    <ApiContext.Provider value={value}>
      <ShellProvider initialScreen="settings" captureKeys={false}>
        <Rows />
      </ShellProvider>
    </ApiContext.Provider>,
  );
  return userEvent.setup();
}

function Bump() {
  const { bumpRevision } = useShell();
  return (
    <button type="button" onClick={bumpRevision}>
      Bump
    </button>
  );
}

afterEach(() => window.history.replaceState(null, "", "/"));

describe("device rows", () => {
  it("lists the paired devices and one summary button named for Sync that opens it", async () => {
    const onOpenSync = vi.fn();
    function Open() {
      const { summary } = useDeviceRows({ syncTitle: "Sync", onOpenSync });
      return summary;
    }
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <Open />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    expect(await screen.findByText("All your devices are up to date")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Sync now" })).toBeInTheDocument();
    await userEvent.setup().click(await screen.findByRole("button", { name: "Sync: How devices sync" }));
    expect(onOpenSync).toHaveBeenCalled();
  });

  it("lists the devices", async () => {
    mount();
    expect(await screen.findByText("Mira's phone", { selector: ".st-row-label" })).toBeInTheDocument();
  });

  it("reads each state from the chip and the summary line, and the device sheet carries the note", async () => {
    const user = mount("sync-waiting");
    expect(await screen.findByText(/^Waiting for Mira's phone/, { selector: ".st-row-label" })).toBeInTheDocument();
    expect(
      screen.getByText("Waiting", { selector: ".ss-chip" }),
    ).toBeInTheDocument();
    await user.click(screen.getByText("Mira's phone", { selector: ".st-row-label" }));
    expect(await screen.findByText(/clock is 3 hours ahead/)).toBeInTheDocument();
  });

  it("opens a device, renames it and forgets it after a confirm that starts on Cancel", async () => {
    const user = mount();
    await user.click(
      await screen.findByRole("button", { name: /Mira's phone/ }),
    );
    const input = screen.getByLabelText("Name");
    await user.clear(input);
    await user.type(input, "Phone 2");
    await user.click(screen.getByRole("button", { name: "Rename" }));
    await waitFor(() =>
      expect(screen.getAllByText("Phone 2").length).toBeGreaterThan(0),
    );
    await user.click(
      screen.getByRole("button", { name: "Forget this device" }),
    );
    expect(
      screen.getByText(
        "Stops syncing with it. Nothing is deleted.",
      ),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getAllByText("Phone 2").length).toBeGreaterThan(0);
    await user.click(
      screen.getByRole("button", { name: "Forget this device" }),
    );
    await user.click(screen.getByRole("button", { name: "Forget" }));
    await waitFor(() => expect(screen.queryByText("Phone 2")).toBeNull());
  });

  it("a slow rename that completes after a reload shows its own fresh view", async () => {
    const base = fixtureApi();
    const first = await base.getSyncStatus();
    const newer = {
      ...first,
      devices: first.devices.map((d) =>
        d.this_device ? d : { ...d, name: "Newest name" },
      ),
    };
    const renamed = {
      ...first,
      devices: first.devices.map((d) =>
        d.this_device ? d : { ...d, name: "Renamed by job" },
      ),
    };
    let calls = 0;
    let releaseRename: (v: typeof first) => void = () => {};
    const api = {
      ...base,
      getSyncStatus: () => Promise.resolve(calls++ === 0 ? first : newer),
      renameSyncDevice: () =>
        new Promise<typeof first>((res) => (releaseRename = res)),
    };
    render(
      <ApiContext.Provider value={api}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <Rows />
          <Bump />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: /Mira's phone/ }),
    );
    const input = screen.getByLabelText("Name");
    await user.clear(input);
    await user.type(input, "Phone 2");
    await user.click(screen.getByRole("button", { name: "Rename" }));
    await user.click(screen.getByRole("button", { name: "Bump" }));
    await waitFor(() =>
      expect(screen.getAllByText("Newest name").length).toBeGreaterThan(0),
    );
    await act(async () => releaseRename(renamed));
    expect(screen.getAllByText("Renamed by job").length).toBeGreaterThan(0);
  });
});

describe("device sheet", () => {
  it("holds a shell layer while open, so the page's pad and key handlers step aside", async () => {
    const Top = () => (
      <output aria-label="top">{useShell().topLayer ?? "none"}</output>
    );
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <Rows />
          <Top />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    expect(screen.getByLabelText("top")).toHaveTextContent("none");
    await user.click(
      await screen.findByRole("button", { name: /Mira's phone/ }),
    );
    expect(
      await screen.findByRole("dialog", { name: "Mira's phone" }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("top")).toHaveTextContent("sheet");
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.getByLabelText("top")).toHaveTextContent("none"),
    );
  });
});
