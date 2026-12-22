import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import synced from "../../api/fixtures/first_run/phone_synced.json";
import type { DeviceSyncOutcome } from "../../bindings/DeviceSyncOutcome";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp, type Overrides } from "../../testApp";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };
const HERE = synced as unknown as FirstRunView;
const EMPTY: FirstRunView = { ...HERE, paired: { ...HERE.paired!, title: "Paired with Mira's PC", games: 0, games_text: "0", stores: [] } };
const outcome = (...problems: string[]): DeviceSyncOutcome => ({ exported: 0, imported: 0, rejected: 0, problems, failures: [] });
const SLOW = { timeout: 9000 };

async function open(overrides: Overrides) {
  const view = renderApp("tonight", { getSyncStatus: () => Promise.reject(new Error("none")), ...overrides }, DUE);
  const finish = vi.spyOn(view.api, "finishFirstRun");
  const answer = vi.spyOn(view.api, "answerCount");
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  return { finish, answer, dialog, join: await within(dialog).findByRole("button", { name: "I already use Moth" }) };
}

describe("first run: I already use Moth", () => {
  it("closing the code before pairing stays on the welcome; pairing brings the library and Open Moth ends setup", async () => {
    const user = userEvent.setup();
    const { dialog, finish, answer, join } = await open({ syncDevicesNow: () => Promise.resolve(outcome()), getFirstRunView: () => Promise.resolve({ ...HERE, paired: pairedYet() ? HERE.paired : null }) });
    await user.click(join);
    await user.click(await screen.findByRole("button", { name: "Close" }));
    expect(within(dialog).getByRole("button", { name: "Import my games" })).toBeInTheDocument();

    await user.click(join);
    await user.click(await screen.findByRole("button", { name: /^Enter a code from another device/ }));
    await user.type(screen.getByRole("textbox", { name: "Enter the code" }), "k7qm2xdf");
    await user.click(screen.getByRole("button", { name: "Join" }));
    await user.click(await screen.findByRole("button", { name: "Combine" }, SLOW));
    await user.click(await screen.findByRole("button", { name: "Done" }));
    expect(await within(dialog).findByRole("heading", { name: "Your library is here" }, SLOW)).toBeInTheDocument();
    expect(within(dialog).getByTestId("join-games")).toHaveTextContent("1,287");
    expect(await within(dialog).findByRole("switch")).toBeInTheDocument();
    expect(answer).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "Open Moth" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument());
    expect(finish).toHaveBeenCalledWith([], false, null, null);
    expect(answer).toHaveBeenCalledTimes(1);

    function pairedYet() {
      return !!document.querySelector(".fj");
    }
  }, 20000);

  it("a first sync that fails says why, never that the library is here, and Try again recovers", async () => {
    const user = userEvent.setup();
    let reachable = false;
    const sync = vi.fn(() => Promise.resolve(reachable ? outcome() : outcome("Mira's PC did not answer.")));
    const { dialog, join } = await open({ syncDevicesNow: sync, getFirstRunView: () => Promise.resolve(HERE) });
    await user.click(join);
    expect(await within(dialog).findByRole("heading", { name: "Sync didn't finish" }, SLOW)).toBeInTheDocument();
    expect(sync).toHaveBeenCalledTimes(3);
    expect(within(dialog).getByText("Mira's PC did not answer.")).toBeInTheDocument();
    expect(within(dialog).queryByText("Your library is here")).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Open Moth" })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: "Import my games" })).toBeInTheDocument();

    reachable = true;
    await user.click(within(dialog).getByRole("button", { name: "Try again" }));
    expect(await within(dialog).findByRole("heading", { name: "Your library is here" }, SLOW)).toBeInTheDocument();
  }, 20000);

  it("an empty library on the other device offers the import instead", async () => {
    const user = userEvent.setup();
    const { dialog, join } = await open({ syncDevicesNow: () => Promise.resolve(outcome()), getFirstRunView: () => Promise.resolve(EMPTY) });
    await user.click(join);
    expect(await within(dialog).findByText("Mira's PC has no games yet. Import yours here and they show up on both.", {}, SLOW)).toBeInTheDocument();
    expect(within(dialog).queryByText("Your library is here")).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Import my games" }));
    expect(await within(dialog).findByRole("heading", { name: "Set up your profile" })).toBeInTheDocument();
  }, 20000);
});
