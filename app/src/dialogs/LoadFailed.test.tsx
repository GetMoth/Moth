import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { SavedRewind } from "../bindings/SavedRewind";
import { ToastProvider } from "../components/Toast";
import { useShell } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { CheckDevice } from "../screens/settings/CheckDevice";
import { PublicPageDialog } from "./PublicPageDialog";
import { RewindsDialog } from "./RewindsDialog";
import { SwapDialog } from "./SwapDialog";

function Grab() {
  const { bumpRevision } = useShell();
  return <button type="button" onClick={bumpRevision}>Bump</button>;
}

function mount(api: MothApi, ui: React.ReactNode) {
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <Grab />
          {ui}
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

const failOnce = <T,>(ok: () => Promise<T>) => {
  let calls = 0;
  return vi.fn(() => (calls++ === 0 ? Promise.reject(new Error("Could not load.")) : ok()));
};

describe("load failures show inline with Retry", () => {
  it("Public page", async () => {
    const base = fixtureApi();
    const getPublicPageView = failOnce(() => base.getPublicPageView());
    mount({ ...base, getPublicPageView }, <PublicPageDialog onClose={() => {}} />);
    expect(await screen.findByText("Could not load.")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Public page" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(screen.queryByText("Could not load.")).toBeNull());
    expect(getPublicPageView).toHaveBeenCalledTimes(2);
  });

  it("Monthly recaps", async () => {
    const base = fixtureApi();
    const listSavedRewinds = failOnce(() => Promise.resolve([] as SavedRewind[]));
    mount({ ...base, listSavedRewinds }, <RewindsDialog onClose={() => {}} />);
    expect(await screen.findByText("Could not load.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText(/first monthly recap appears/)).toBeInTheDocument();
    expect(screen.queryByText("Could not load.")).toBeNull();
  });

  it("Swap", async () => {
    const base = fixtureApi();
    const getSwapView = failOnce(() => base.getSwapView());
    mount({ ...base, getSwapView }, <SwapDialog onClose={() => {}} />);
    expect(await screen.findByText("Could not load.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(screen.queryByText("Could not load.")).toBeNull());
    expect(getSwapView).toHaveBeenCalledTimes(2);
  });

  it("Check this device", async () => {
    const base = fixtureApi();
    const getSelfCheckView = failOnce(() => base.getSelfCheckView());
    mount({ ...base, getSelfCheckView }, <CheckDevice />);
    expect(await screen.findByText("Could not load.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(document.querySelector('[data-row="check-device"]')).not.toBeNull());
  });
});

describe("dialogs follow the data", () => {
  it("Public page reloads on revision, so Undo shows through", async () => {
    const base = fixtureApi();
    const getPublicPageView = vi.fn(() => base.getPublicPageView());
    mount({ ...base, getPublicPageView }, <PublicPageDialog onClose={() => {}} />);
    await waitFor(() => expect(getPublicPageView).toHaveBeenCalledTimes(1));
    await userEvent.click(screen.getByRole("button", { name: "Bump" }));
    await waitFor(() => expect(getPublicPageView).toHaveBeenCalledTimes(2));
  });

  it("Make public runs once on a double click", async () => {
    const base = fixtureApi();
    const view = await base.getPublicPageView();
    let release = () => {};
    const setSetting = vi.fn(
      () =>
        new Promise<Awaited<ReturnType<MothApi["setSetting"]>>>((resolve) => {
          release = () => resolve({ toast: "Saved.", undo: null } as never);
        }),
    );
    mount({ ...base, setSetting, getPublicPageView: () => Promise.resolve({ ...view, banner: { title: "Private", body: "Only you.", cta: "Make public" } }) }, <PublicPageDialog onClose={() => {}} />);
    await userEvent.dblClick(await screen.findByRole("button", { name: "Make public" }));
    expect(setSetting).toHaveBeenCalledTimes(1);
    release();
  });

  it("Monthly recaps reloads on revision", async () => {
    const base = fixtureApi();
    const listSavedRewinds = vi.fn(() => Promise.resolve([] as SavedRewind[]));
    mount({ ...base, listSavedRewinds }, <RewindsDialog onClose={() => {}} />);
    await waitFor(() => expect(listSavedRewinds).toHaveBeenCalledTimes(1));
    await userEvent.click(screen.getByRole("button", { name: "Bump" }));
    await waitFor(() => expect(listSavedRewinds).toHaveBeenCalledTimes(2));
  });
});
