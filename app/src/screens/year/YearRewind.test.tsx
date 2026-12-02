import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { YearView } from "../../bindings/YearView";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { Year } from "./Year";

function Probe() {
  const { rewindScope } = useShell();
  return <div data-testid="scope">{rewindScope ? JSON.stringify(rewindScope) : "none"}</div>;
}

function setup(patch: (v: YearView) => YearView = (v) => v) {
  const base = fixtureApi();
  const api: MothApi = { ...base, getYearView: vi.fn((q) => base.getYearView(q).then(patch)) };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="year" captureKeys={false}>
          <Year />
          <Probe />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("Rewind entry points", () => {
  it("the card's Rewind button opens its scope", async () => {
    setup();
    await userEvent.click(await screen.findByRole("button", { name: "Play the August recap" }));
    expect(screen.getByTestId("scope")).toHaveTextContent('{"kind":"month","year":2026,"month":8}');
  });

  it("is disabled with the view's label when the year is not playable", async () => {
    setup((v) => ({ ...v, card: { ...v.card, rewind: { playable: false, label: "The monthly recap fills in as you play", scope: null } } }));
    const button = await screen.findByRole("button", { name: "The monthly recap fills in as you play" });
    expect(button).toBeDisabled();
    await userEvent.click(button);
    expect(screen.getByTestId("scope")).toHaveTextContent("none");
  });

  it("a finished month's panel opens that month's Rewind", async () => {
    setup();
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    expect(screen.queryByRole("button", { name: "Play this month's recap" })).toBeNull();
    await userEvent.click(await screen.findByLabelText("This year"));
    await userEvent.click(await screen.findByRole("button", { name: /^Feb,/ }));
    await userEvent.click(await screen.findByRole("button", { name: "Play this month's recap" }));
    await waitFor(() => expect(screen.getByTestId("scope")).toHaveTextContent('{"kind":"month","year":2026,"month":2}'));
  });
});
