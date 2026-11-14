import { render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastContext } from "../components/toast-context";
import { useInboxList, needCount } from "./inboxText";
import { InboxPanel } from "./Inbox";
import { ShellProvider } from "./ShellProvider";
import { useReleaseMovedInbox } from "./useReleaseMovedInbox";

function Probe() {
  useReleaseMovedInbox();
  const items = useInboxList();
  return (
    <>
      <span data-testid="count">{needCount(items)}</span>
      <InboxPanel items={items} />
    </>
  );
}

it("shows a moved release in Needs you with no buttons and no count", async () => {
  const api = { ...fixtureApi(), getReleaseMoved: vi.fn(() => Promise.resolve([{ appid: "10", title: "Hades", kind: "Release date moved", text: "Witcher 4 moved from 12 Mar 2027 to 2 Apr 2027. Finish by moved with it.", source: "From Steam" }])) };
  render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={vi.fn()}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <Probe />
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
  expect(await screen.findByText(/Witcher 4 moved from/)).toBeInTheDocument();
  expect(screen.getByText("Hades · From Steam")).toBeInTheDocument();
  await waitFor(() => expect(screen.getByTestId("count")).toHaveTextContent("0"));
  expect(screen.queryByRole("button")).toBeNull();
});
