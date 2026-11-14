import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ResultAction } from "../bindings/ResultAction";
import type { SendOutcome } from "../bindings/SendOutcome";
import { renderApp } from "../testApp";

const act = (button: ResultAction["button"], label: string, lamp: boolean): ResultAction => ({ button, label, lamp });
const outcome = (result: SendOutcome["result"], message: string, actions: ResultAction[]): SendOutcome => ({ result, message, report_id: null, issue_number: null, actions });

async function open(sendReport: () => Promise<SendOutcome>, extra = {}) {
  const user = userEvent.setup();
  const view = renderApp("settings", { sendReport, ...extra });
  await user.click(await screen.findByRole("button", { name: /^Help/ }));
  await user.click((await screen.findAllByRole("button", { name: "Send a report" }))[0]!);
  await screen.findByTestId("report-sections");
  return { user, ...view };
}

describe("SendReportDialog", () => {
  it("is one dialog: an About line, four sections in the real report, a note and the three buttons", async () => {
    await open(() => Promise.resolve(outcome("sent", "Thanks.", [])));
    expect(screen.getByTestId("report-about")).toHaveTextContent(/^About: /);
    const sections = within(screen.getByTestId("report-sections"));
    for (const t of ["Summary", "Last log lines", "State counts", "Sync trace"]) expect(sections.getByText(t)).toBeInTheDocument();
    expect(screen.getByTestId("report-summary").className).toContain("rp-lines");
    expect(screen.getByRole("button", { name: "Send" }).className).toContain("btn-primary");
    expect(screen.getByRole("button", { name: "Save to file" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "GitHub issue" })).toBeInTheDocument();
    expect(screen.queryByText("Report a bug")).toBeNull();
  });

  it("sections collapse and open", async () => {
    const { user } = await open(() => Promise.resolve(outcome("sent", "Thanks.", [])));
    expect(screen.queryByTestId("report-counts")).toBeNull();
    await user.click(screen.getByRole("button", { name: /State counts/ }));
    expect(screen.getByTestId("report-counts")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /State counts/ }));
    expect(screen.queryByTestId("report-counts")).toBeNull();
  });

  it("the note rides into the preview and the send", async () => {
    const send = vi.fn(() => Promise.resolve(outcome("sent", "Thanks.", [act("close", "Close", true)])));
    const { user } = await open(send);
    await user.type(screen.getByLabelText("Note (optional)"), "after wake");
    await waitFor(() => expect(screen.getByTestId("report-summary")).toHaveTextContent("note: after wake"));
    await user.click(screen.getByRole("button", { name: "Send" }));
    expect(send).toHaveBeenCalledWith("after wake", undefined);
  });

  it("shows sent in place with Close lit, then closes", async () => {
    const { user } = await open(() => Promise.resolve(outcome("sent", "Thanks. Report saved.", [act("close", "Close", true)])));
    await user.click(screen.getByRole("button", { name: "Send" }));
    const done = await screen.findByText("Thanks. Report saved.");
    expect(done.closest("[data-result]")?.getAttribute("data-result")).toBe("sent");
    await user.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByText("Thanks. Report saved.")).toBeNull());
  });

  it.each([
    ["offline", "No connection. Nothing was sent.", [act("close", "Close", false), act("save_to_file", "Save to file", true)]],
    ["too_large", "That report is too large to send.", [act("save_to_file", "Save to file", true), act("close", "Close", false)]],
    ["rate_limited", "Too many reports just now.", [act("save_to_file", "Save to file", false), act("close", "Close", true)]],
    ["failed", "The report could not be sent.", [act("save_to_file", "Save to file", false), act("try_again", "Try again", true)]],
  ] as const)("shows %s in place with the buttons Rust chose", async (result, message, actions) => {
    const { user } = await open(() => Promise.resolve(outcome(result, message, [...actions])));
    await user.click(screen.getByRole("button", { name: "Send" }));
    const line = await screen.findByText(message);
    expect(line.closest("[data-result]")?.getAttribute("data-result")).toBe(result);
    for (const a of actions) {
      const button = screen.getByRole("button", { name: a.label });
      expect(button.className.includes("btn-primary")).toBe(a.lamp);
    }
  });

  it("Try again sends once more", async () => {
    const send = vi.fn(() => Promise.resolve(outcome("failed", "The report could not be sent.", [act("try_again", "Try again", true)])));
    const { user } = await open(send);
    await user.click(screen.getByRole("button", { name: "Send" }));
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  });

  it("Save to file from a result saves the same report", async () => {
    const save = vi.fn(() => Promise.resolve("Report saved to /x/moth-report-2026-10-22.txt."));
    const { user } = await open(() => Promise.resolve(outcome("offline", "No connection. Nothing was sent.", [act("save_to_file", "Save to file", true)])), { saveReportToFile: save });
    await user.click(screen.getByRole("button", { name: "Send" }));
    await user.click(await screen.findByRole("button", { name: "Save to file" }));
    await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
    expect(await screen.findByText(/moth-report-2026-10-22\.txt/)).toBeInTheDocument();
  });

  it("opens a GitHub issue with the summary only", async () => {
    const issue = vi.fn(() => Promise.resolve());
    const { user } = await open(() => Promise.resolve(outcome("sent", "ok", [])), { openReportIssue: issue });
    await user.click(screen.getByRole("button", { name: "GitHub issue" }));
    expect(issue).toHaveBeenCalledTimes(1);
  });
});

describe("a crash report", () => {
  it("is the same dialog with the crash subject, and Don't offer again tells Rust", async () => {
    const user = userEvent.setup();
    window.history.pushState({}, "", "/?scene=crash");
    try {
      const { api } = renderApp("tonight");
      const answer = vi.spyOn(api, "answerCrashOffer");
      await screen.findByTestId("report-sections");
      expect(screen.getByTestId("report-about")).toHaveTextContent("About: Moth closed unexpectedly");
      await user.click(await screen.findByRole("checkbox", { name: "Don't offer this again" }));
      await user.click(screen.getByRole("button", { name: "Close" }));
      expect(answer).toHaveBeenCalledWith(true);
      await waitFor(() => expect(screen.queryByTestId("report-sections")).toBeNull());
    } finally {
      window.history.pushState({}, "", "/");
    }
  });
  it("typing a note rebuilds the preview once, not per keystroke", async () => {
    const { fixtureApi } = await import("../api/fixture");
    const base = fixtureApi();
    const build = vi.fn(base.buildReportPreview.bind(base));
    const { user } = await open(() => Promise.resolve(outcome("sent", "Thanks.", [])), { buildReportPreview: build });
    const before = build.mock.calls.length;
    await user.type(screen.getByLabelText("Note (optional)"), "abcde");
    await waitFor(() => expect(build).toHaveBeenLastCalledWith("abcde", undefined));
    expect(build.mock.calls.length - before).toBe(1);
  });

  it("a later preview failure toasts but keeps the dialog and the typed note", async () => {
    const { fixtureApi } = await import("../api/fixture");
    const base = fixtureApi();
    const build = vi.fn((note: string, problem?: string) => (note ? Promise.reject(new Error("preview broke")) : base.buildReportPreview(note, problem)));
    const { user } = await open(() => Promise.resolve(outcome("sent", "Thanks.", [])), { buildReportPreview: build });
    await user.type(screen.getByLabelText("Note (optional)"), "keep me");
    expect(await screen.findByText("preview broke")).toBeInTheDocument();
    expect(screen.getByLabelText("Note (optional)")).toHaveValue("keep me");
    expect(screen.getByTestId("report-sections")).toBeInTheDocument();
  });

  it("a first preview failure toasts and closes the dialog", async () => {
    const user = userEvent.setup();
    renderApp("settings", { buildReportPreview: () => Promise.reject(new Error("no report")) });
    await user.click(await screen.findByRole("button", { name: /^Help/ }));
    await user.click((await screen.findAllByRole("button", { name: "Send a report" }))[0]!);
    expect(await screen.findByText("no report")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});
