import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { InboxPanel } from "../../shell/Inbox";
import { useInboxList } from "../../shell/inboxText";
import { ShellProvider } from "../../shell/ShellProvider";
import { useRewindNudges } from "./useRewindNudges";

function Harness() {
  useRewindNudges();
  const { rewindScope } = useShell();
  return (
    <>
      <InboxPanel items={useInboxList()} />
      <span data-testid="scope">{rewindScope ? JSON.stringify(rewindScope) : "none"}</span>
    </>
  );
}

function setup() {
  const base = fixtureApi();
  const api: MothApi = { ...base, dismissRewindNudge: vi.fn(base.dismissRewindNudge.bind(base)) };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <Harness />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("Rewind nudge", () => {
  it("shows a Needs-you item that plays the month", async () => {
    setup();
    await screen.findByText("Your August Rewind is ready");
    expect(screen.getByText("52.4h across 9 games. Take a look back.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Play this month's Rewind" }));
    expect(screen.getByTestId("scope")).toHaveTextContent('{"kind":"month","year":2026,"month":8}');
  });

  it("Dismiss calls dismissRewindNudge and removes the item", async () => {
    const api = setup();
    await screen.findByText("Your August Rewind is ready");
    await userEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(api.dismissRewindNudge).toHaveBeenCalledWith("rewind:2026-08");
    await waitFor(() => expect(screen.queryByText("Your August Rewind is ready")).toBeNull());
  });
});
