import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { SessionEntry } from "../../bindings/SessionEntry";
import type { SessionsPage } from "../../bindings/SessionsPage";
import type { SessionsTab as Sessions } from "../../bindings/SessionsTab";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { SessionsTab } from "./SessionsTab";
import type { CardMutations } from "./useCardMutations";

const ENTRY: SessionEntry = {
  id: 42,
  device: "Desktop",
  logo: "steam",
  icon: "desktop",
  time: "20:00 – 21:30",
  length_label: "1h 30m",
  minutes: 90,
  kind: "recorded",
  kind_label: "Recorded",
  edited: false,
  recovered: false,
  clock_off: null,
};

const SAMPLE: Sessions = {
  count: 6,
  count_label: "6 sessions",
  last_line: "Last played 10 Apr",
  months: Array.from("JFMAMJJASOND", (letter, i) => ({
    letter,
    height: i === 0 ? 80 : 0,
    tier: i === 0 ? "top" : "empty",
    tip: "1h",
  })),
  recent: [],
  busiest_month: 0,
  days: [
    {
      day: "2026-04-10",
      day_label: "10 Apr",
      total_label: "1h 30m",
      sessions: [ENTRY],
    },
  ],
  more_label: "5 more sessions",
  earlier_label: "5 earlier sessions",
  fix: {
    modes: [],
    value: 1.5,
    step: 0.5,
    can_step_down: true,
    has_adjustment: false,
    tracked_hours: 1.5,
    note: "",
  },
  idle_line: null,
};

const STUB_MUTATIONS = { busy: false } as unknown as CardMutations;

function renderTab(api: MothApi) {
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">
          <SessionsTab appid="1" sessions={SAMPLE} mutations={STUB_MUTATIONS} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("SessionsTab (F6)", () => {
  it("exposes Edit, Split, Move, and Delete in the row overflow menu and deletes via editYearSession", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const editYearSession = vi.fn(base.editYearSession.bind(base));
    renderTab({ ...base, editYearSession });
    await user.click(screen.getByRole("button", { name: `Options for 10 Apr, ${ENTRY.device} ${ENTRY.time}` }));
    expect(screen.getByRole("menuitem", { name: "Edit times" })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Split" })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Move to another game" })).toBeTruthy();
    await user.click(screen.getByRole("menuitem", { name: "Delete" }));
    await waitFor(() => expect(editYearSession).toHaveBeenCalledWith({ action: "delete", id: 42 }));
  });

  it("loads earlier sessions when the more button is clicked", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const nextPage: SessionsPage = {
      days: [
        ...SAMPLE.days,
        {
          day: "2026-03-01",
          day_label: "1 Mar",
          total_label: "45m",
          sessions: [{ ...ENTRY, id: 41, time: "18:00 – 18:45", length_label: "45m", minutes: 45 }],
        },
      ],
      more_label: null,
      shown: 2,
      total: 2,
    };
    const getCardSessions = vi.fn(() => Promise.resolve(nextPage));
    renderTab({ ...base, getCardSessions });
    await user.click(screen.getByRole("button", { name: "5 more sessions" }));
    await waitFor(() => expect(getCardSessions).toHaveBeenCalledWith("1", 31));
    expect(await screen.findByText("1 Mar")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "5 more sessions" })).toBeNull();
  });

  it("drops earlier sessions read before a change when reading them again fails", async () => {
    const user = userEvent.setup();
    const older = { day: "2026-03-01", day_label: "1 Mar", total_label: "45m", sessions: [{ ...ENTRY, id: 41 }] };
    const getCardSessions = vi
      .fn<MothApi["getCardSessions"]>()
      .mockResolvedValueOnce({ days: [...SAMPLE.days, older], more_label: null, shown: 2, total: 2 })
      .mockRejectedValue(new Error("locked"));
    const api = { ...fixtureApi(), getCardSessions };
    const tab = (sessions: Sessions) => (
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider>
            <SessionsTab appid="1" sessions={sessions} mutations={{} as CardMutations} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>
    );
    const { rerender } = render(tab(SAMPLE));
    await user.click(screen.getByRole("button", { name: "5 more sessions" }));
    expect(await screen.findByText("1 Mar")).toBeTruthy();
    rerender(tab({ ...SAMPLE }));
    await waitFor(() => expect(screen.queryByText("1 Mar")).toBeNull());
    expect(screen.getByText("10 Apr")).toBeTruthy();
  });
});
