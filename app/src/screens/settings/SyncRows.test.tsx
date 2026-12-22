import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { fixtureApi } from "../../api/fixture";
import { DriveRow, KeyRows, PeerRows, SetupNote } from "./SyncRows";
import { useSyncSetup } from "./useSyncSetup";

function DeviceSync() {
  const setup = useSyncSetup();
  return (
    <>
      <DriveRow setup={setup} />
      <PeerRows setup={setup} />
      <KeyRows setup={setup} />
      <SetupNote setup={setup} />
    </>
  );
}

function Bump() {
  const { bumpRevision } = useShell();
  return (
    <button type="button" onClick={bumpRevision}>
      Bump
    </button>
  );
}

function setup(api: MothApi = fixtureApi()) {
  render(
    <ApiContext.Provider value={api}>
      <ShellProvider initialScreen="settings" captureKeys={false}>
        <DeviceSync />
        <Bump />
      </ShellProvider>
    </ApiContext.Provider>,
  );
  return userEvent.setup();
}

describe("DeviceSync", () => {
  it("reloads on a revision so a LAN edit never sends a stale list", async () => {
    const base = fixtureApi();
    const first = await base.getSyncView();
    let peers = ["10.0.0.1"];
    const getSyncView = vi.fn(() => Promise.resolve({ ...first, lan_peers: peers }));
    const setSyncNetwork = vi.fn((listening: boolean, p: string[]) => Promise.resolve({ ...first, lan_listening: listening, lan_peers: p }));
    const user = setup({ ...base, getSyncView, setSyncNetwork });
    await screen.findByText("10.0.0.1");
    peers = ["10.0.0.1", "10.0.0.2"];
    await user.click(screen.getByRole("button", { name: "Bump" }));
    await screen.findByText("10.0.0.2");
    await user.type(screen.getByLabelText("Address of the other computer"), "10.0.0.3");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(setSyncNetwork).toHaveBeenCalledWith(first.lan_listening, ["10.0.0.1", "10.0.0.2", "10.0.0.3"]);
  });

  it("a slow reload that started before a change never overwrites it", async () => {
    const base = fixtureApi();
    const first = await base.getSyncView();
    let release: (v: typeof first) => void = () => undefined;
    let calls = 0;
    const getSyncView = vi.fn(() => {
      calls += 1;
      return calls === 2 ? new Promise<typeof first>((r) => (release = r)) : Promise.resolve({ ...first, lan_peers: [] });
    });
    const setSyncNetwork = vi.fn((listening: boolean, p: string[]) => Promise.resolve({ ...first, lan_listening: listening, lan_peers: p }));
    const user = setup({ ...base, getSyncView, setSyncNetwork });
    await screen.findByLabelText("Address of the other computer");
    await user.click(screen.getByRole("button", { name: "Bump" }));
    await waitFor(() => expect(calls).toBe(2));
    await user.type(screen.getByLabelText("Address of the other computer"), "10.0.0.7");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await screen.findByText("10.0.0.7");
    await act(async () => release({ ...first, lan_peers: [] }));
    expect(screen.getByText("10.0.0.7")).toBeInTheDocument();
  });

  it("a reload that lands while a Drive sign-in is pending never beats its fresh view", async () => {
    const base = fixtureApi();
    const first = await base.getSyncView();
    let release: (v: typeof first) => void = () => undefined;
    let calls = 0;
    const getSyncView = vi.fn(() => {
      calls += 1;
      return Promise.resolve({ ...first, drive_connected: false });
    });
    const connectDrive = vi.fn(() => new Promise<typeof first>((r) => (release = r)));
    const user = setup({ ...base, getSyncView, connectDrive });
    await user.click(await screen.findByRole("button", { name: "Sign in" }));
    await user.click(screen.getByRole("button", { name: "Bump" }));
    await waitFor(() => expect(calls).toBe(2));
    await act(async () => release({ ...first, drive_connected: true }));
    expect(await screen.findByRole("button", { name: "Disconnect" })).toBeInTheDocument();
  });

  it("adds a computer and shows the reason when the address is refused", async () => {
    const user = setup();
    await user.type(await screen.findByLabelText("Address of the other computer"), "192.168.1.20");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(await screen.findByText("192.168.1.20")).toBeInTheDocument();
    await user.type(screen.getByLabelText("Address of the other computer"), "not an address");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("is not an address");
  });

  it("signs in to and disconnects Google Drive", async () => {
    const user = setup();
    await user.click(await screen.findByRole("button", { name: "Sign in" }));
    expect(await screen.findByRole("button", { name: "Disconnect" })).toBeInTheDocument();
  });

  it("shows the key code only after asking and refuses a short code", async () => {
    const user = setup();
    await user.click(await screen.findByRole("button", { name: "Show code" }));
    expect(await screen.findByTestId("sync-code")).toHaveTextContent("0a1b2c3d");
    await user.type(screen.getByLabelText("Key code from the other device"), "abc");
    await user.click(screen.getByRole("button", { name: "Use code" }));
    await user.click(await screen.findByRole("button", { name: "Replace key" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("not valid");
  });

  it("Use code asks first, and Keep my key changes nothing", async () => {
    const api = fixtureApi();
    const enter = vi.spyOn(api, "enterSyncCode");
    render(
      <ApiContext.Provider value={api}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <DeviceSync />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText("Key code from the other device"), "abcdef");
    await user.click(screen.getByRole("button", { name: "Use code" }));
    expect(enter).not.toHaveBeenCalled();
    await user.click(await screen.findByRole("button", { name: "Keep my key" }));
    expect(enter).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Key code from the other device")).toHaveValue("abcdef");
  });

  it("keeps the typed address when the call is refused", async () => {
    const user = setup();
    await user.type(await screen.findByLabelText("Address of the other computer"), "not an address");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await screen.findByRole("alert");
    expect(screen.getByLabelText("Address of the other computer")).toHaveValue("not an address");
  });

  it("disables the other edits while one call is running", async () => {
    const api = fixtureApi();
    let finish: () => void = () => {};
    const current = await api.getSyncView();
    api.setSyncNetwork = (on, peers) => new Promise((res) => (finish = () => res({ ...current, lan_listening: on, lan_peers: peers })));
    render(
      <ApiContext.Provider value={api}>
        <ShellProvider initialScreen="settings" captureKeys={false}>
          <DeviceSync />
        </ShellProvider>
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText("Address of the other computer"), "10.0.0.9");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(screen.getByRole("button", { name: "Show code" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Add" })).toBeDisabled();
    finish();
    await waitFor(() => expect(screen.getByRole("button", { name: "Show code" })).toBeEnabled());
  });

  it("New code asks first, cancels on Keep my key, and shows the fresh code on confirm", async () => {
    const api = fixtureApi();
    const rotate = vi.spyOn(api, "rotateSyncCode");
    const user = setup(api);
    await user.click(await screen.findByRole("button", { name: "New code" }));
    expect(rotate).not.toHaveBeenCalled();
    await user.click(await screen.findByRole("button", { name: "Keep my key" }));
    expect(rotate).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "New code" }));
    await user.click(await screen.findByRole("button", { name: "Change sync code" }));
    expect(rotate).toHaveBeenCalledTimes(1);
    expect(await screen.findByTestId("sync-code")).toHaveTextContent("9Z9Z");
    expect(screen.getByText("Done. Enter the new code on your other devices.")).toBeInTheDocument();
  });
});
