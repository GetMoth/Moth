import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { useShell } from "../shell/context";
import { useInboxList } from "../shell/inboxText";
import { ShellProvider } from "../shell/ShellProvider";
import { useUnmatchedInbox } from "../shell/useUnmatchedInbox";
import { Dialogs } from "./Dialogs";

const TUNIC = "/home/mira/Games/Heroic/Tunic";
const UNPACKING = "/home/mira/Games/Itch/Unpacking";

function Opener({ id }: { id: string }) {
  const { openDialog } = useShell();
  useEffect(() => openDialog({ kind: "unmatched", id }), [openDialog, id]);
  return null;
}

function withApi(extra: Partial<MothApi>): MothApi {
  const base = fixtureApi();
  return {
    ...base,
    getUnmatchedCandidates: vi.fn(base.getUnmatchedCandidates.bind(base)),
    resolveUnmatched: vi.fn(base.resolveUnmatched.bind(base)),
    ignoreUnmatched: vi.fn(base.ignoreUnmatched.bind(base)),
    ...extra,
  };
}

function mount(api: MothApi, children: React.ReactNode) {
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">{children}</ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("UnmatchedDialog", () => {
  it("searches with the program's own name first, then adds the chosen game", async () => {
    const user = userEvent.setup();
    const api = withApi({});
    mount(api, <><Opener id={TUNIC} /><Dialogs /></>);
    await screen.findByRole("dialog", { name: "Which game is Tunic?" });
    expect(api.getUnmatchedCandidates).toHaveBeenCalledWith(TUNIC, "Tunic");
    await user.click(await screen.findByRole("button", { name: "Tunic" }));
    expect(api.resolveUnmatched).toHaveBeenCalledWith(TUNIC, { kind: "existing_game", appid: "local:tunic" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("resolves once when the same match is clicked twice while it saves", async () => {
    const user = userEvent.setup();
    const api = withApi({ resolveUnmatched: vi.fn(() => new Promise<never>(() => undefined)) });
    mount(api, <><Opener id={TUNIC} /><Dialogs /></>);
    const hit = await screen.findByRole("button", { name: "Tunic" });
    await user.click(hit);
    await user.click(hit);
    expect(api.resolveUnmatched).toHaveBeenCalledTimes(1);
  });

  it("adds the typed name as a new game", async () => {
    const user = userEvent.setup();
    const api = withApi({});
    mount(api, <><Opener id={TUNIC} /><Dialogs /></>);
    const input = await screen.findByRole("textbox", { name: "Search your games" });
    await user.clear(input);
    await user.type(input, "Tunic Demo");
    await user.click(await screen.findByRole("button", { name: "Add as new game: Tunic Demo" }));
    expect(api.resolveUnmatched).toHaveBeenCalledWith(TUNIC, { kind: "new_game", name: "Tunic Demo" });
  });

  it("stays open and says why when Rust refuses", async () => {
    const user = userEvent.setup();
    const api = withApi({ resolveUnmatched: () => Promise.reject(new Error("Tunic is already in your Library. Pick it from the list instead.")) });
    mount(api, <><Opener id={TUNIC} /><Dialogs /></>);
    await user.click(await screen.findByRole("button", { name: "Add as new game: Tunic" }));
    expect(await screen.findByText(/already in your Library/)).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("closes with the reason when the program is gone", async () => {
    const user = userEvent.setup();
    const base = withApi({});
    let gone = false;
    const api = withApi({
      resolveUnmatched: () => {
        gone = true;
        return Promise.reject(new Error("That program is no longer waiting."));
      },
      getUnmatched: () => base.getUnmatched().then((v) => (gone ? { ...v, items: v.items.filter((i) => i.id !== TUNIC) } : v)),
    });
    mount(api, <><Opener id={TUNIC} /><Dialogs /></>);
    await user.click(await screen.findByRole("button", { name: "Add as new game: Tunic" }));
    expect(await screen.findByText("That program is no longer waiting.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("a late answer after the dialog was closed leaves the next dialog open", async () => {
    const user = userEvent.setup();
    const base = withApi({});
    let gone = false;
    let late: ((v: Awaited<ReturnType<MothApi["getUnmatched"]>>) => void) | null = null;
    const api = withApi({
      resolveUnmatched: () => {
        gone = true;
        return Promise.reject(new Error("That program is no longer waiting."));
      },
      getUnmatched: () => {
        if (gone && late === null) return new Promise((resolve) => (late = resolve));
        return base.getUnmatched();
      },
    });
    function OpenOther() {
      const { openDialog } = useShell();
      return <button onClick={() => openDialog({ kind: "unmatched", id: UNPACKING })}>open other</button>;
    }
    mount(api, <><Opener id={TUNIC} /><OpenOther /><Dialogs /></>);
    await user.click(await screen.findByRole("button", { name: "Add as new game: Tunic" }));
    await screen.findByText("That program is no longer waiting.");
    await waitFor(() => expect(late).not.toBeNull());
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await user.click(screen.getByRole("button", { name: "open other" }));
    await screen.findByRole("dialog", { name: "Which game is Unpacking?" });
    const items = (await base.getUnmatched()).items.filter((i) => i.id !== TUNIC);
    late!({ items });
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.getByRole("dialog", { name: "Which game is Unpacking?" })).toBeInTheDocument();
  });
});

function InboxProbe() {
  useUnmatchedInbox();
  const items = useInboxList();
  return (
    <ul>
      {items.map((i) => (
        <li key={i.id} aria-label={i.id}>
          <span>{`${i.kind}: ${i.title}`}</span>
          {i.actions.map((a) => (
            <button key={a.id} onClick={a.run}>{`${a.label} ${i.id}`}</button>
          ))}
        </li>
      ))}
    </ul>
  );
}

describe("the Needs-you items", () => {
  it("is one item per program, worded by Rust, with Add and Ignore", async () => {
    mount(withApi({}), <InboxProbe />);
    expect(await screen.findByText("New program: Moth saw Tunic running for 2h 5m. Which game is it?")).toBeInTheDocument();
    expect(screen.getByText("New program: Moth saw Unpacking running for 35m. Which game is it?")).toBeInTheDocument();
    const row = screen.getByLabelText(`unmatched:${TUNIC}`);
    expect(within(row).getByRole("button", { name: `Add unmatched:${TUNIC}` })).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: `Ignore unmatched:${TUNIC}` })).toBeInTheDocument();
  });

  it("Ignore answers through the undoable path and the item goes", async () => {
    const user = userEvent.setup();
    const api = withApi({});
    mount(api, <InboxProbe />);
    await user.click(await screen.findByRole("button", { name: `Ignore unmatched:${TUNIC}` }));
    expect(api.ignoreUnmatched).toHaveBeenCalledWith(TUNIC);
    await waitFor(() => expect(screen.queryByLabelText(`unmatched:${TUNIC}`)).toBeNull());
    expect(screen.getByLabelText("unmatched:/home/mira/Games/Itch/Unpacking")).toBeInTheDocument();
  });

  it("has no item when nothing is waiting", async () => {
    const api = withApi({ getUnmatched: () => Promise.resolve({ items: [] }) });
    mount(api, <InboxProbe />);
    await waitFor(() => expect(api.getUnmatched).toBeDefined());
    expect(screen.queryByText(/New program/)).toBeNull();
  });
});
