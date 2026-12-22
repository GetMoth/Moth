import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { testApi } from "../../testApp";
import type { ImportReport as Report } from "../../bindings/ImportReport";
import { ToastProvider } from "../../components/Toast";
import { ImportReport } from "./ImportReport";

const report: Report = {
  file_name: "games_export.json",
  headline: "games_export.json · 2 rows read",
  note: "Moth only adds.",
  undo_label: "Undo import",
  nothing_new: null,
  counts: [{ label: "Games added", value: "2" }],
  conflicts: [],
  groups: [],
  undo_item: "Undo",
  undone: "Undone",
  same: {
    title: "Maybe the same game", count: "2 to decide", note: "n", merge_all: "Merge all", keep_all: "Keep all separate", merge: "Merge", keep: "Keep separate", merged: "Merged", undo: "Undo", kept: "Kept separate · won't ask again", new_sub: "Added", existing_sub: "Have",
    pairs: [
      { new_appid: "local:a", new_name: "Witcher 3 GOTY", existing_appid: "292030", existing_name: "The Witcher 3" },
      { new_appid: "local:b", new_name: "Hollow Knight Voidheart", existing_appid: "367520", existing_name: "Hollow Knight" },
    ],
  },
};

function setup() {
  const add = vi.fn(() => Promise.resolve({ undo: "tok" }));
  const api = testApi({ addCopy: add as never, undo: vi.fn(() => Promise.resolve(null)) as never });
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ImportReport report={report} onChanged={() => undefined} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return add;
}

describe("ImportReport same-game block", () => {
  it("merges one pair and keeps the other", async () => {
    const add = setup();
    fireEvent.click(screen.getAllByRole("button", { name: "Merge" })[0]!);
    await waitFor(() => expect(screen.getByText("Merged")).toBeTruthy());
    expect(add).toHaveBeenCalledWith("local:a", "292030");
    fireEvent.click(screen.getByRole("button", { name: "Keep separate" }));
    expect(screen.getByText("Kept separate · won't ask again")).toBeTruthy();
  });

  it("merges every open pair with Merge all", async () => {
    const add = setup();
    fireEvent.click(screen.getByRole("button", { name: "Merge all" }));
    await waitFor(() => expect(add).toHaveBeenCalledTimes(2));
  });
});

describe("ImportReport header, undo and empty state", () => {
  it("shows the headline, offers Undo import and reports nothing new with Done", () => {
    const onUndo = vi.fn();
    const onDone = vi.fn();
    const { rerender } = render(<ImportReport report={{ ...report, same: null }} onChanged={() => undefined} onUndo={onUndo} />);
    expect(screen.getByText("games_export.json · 2 rows read")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Undo import" }));
    expect(onUndo).toHaveBeenCalled();
    rerender(<ImportReport report={{ ...report, nothing_new: { title: "Nothing new in this file", body: "All 2 rows are already in Moth.", done: "Done" } }} onChanged={() => undefined} onDone={onDone} />);
    expect(screen.getByText("Nothing new in this file")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(onDone).toHaveBeenCalled();
  });

  it("lists every skipped line, also ones that read the same, without a key clash", () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const row = { appid: null, name: "Line 4", detail: "No game name", line: null, undo: null };
    const skipped = (n: number): Report["groups"] => [{ id: "skipped", title: "Skipped", items: Array.from({ length: n }, () => row) }];
    const same = { ...report, same: null, groups: skipped(2), conflicts: ["Note", "Note"] };
    const shown = (r: Report) => (
      <ApiContext.Provider value={testApi()}>
        <ToastProvider>
          <ImportReport report={r} onChanged={() => undefined} />
        </ToastProvider>
      </ApiContext.Provider>
    );
    const { rerender } = render(shown(same));
    rerender(shown({ ...same, groups: skipped(3) }));
    expect(screen.getAllByText("No game name")).toHaveLength(3);
    expect(screen.getAllByText("Note")).toHaveLength(2);
    expect(errors).not.toHaveBeenCalled();
    errors.mockRestore();
  });
});

describe("ImportReport per-game lists", () => {
  const game = (name: string, undo: string | null) => ({ appid: `local:${name}`, name, detail: "9h", line: null, undo });
  const lists: Report = {
    ...report,
    same: null,
    groups: [
      { id: "added", title: "Added", items: ["Tunic", "Celeste", "Hades", "Inside", "Limbo", "Portal", "Braid"].map((n) => game(n, `tok:${n}`)) },
      { id: "matched", title: "Matched to your library", items: [game("Portal 2", null)] },
    ],
  };

  it("takes back one game, marks it Undone and keeps the rest", async () => {
    const undo = vi.fn(() => Promise.resolve(null));
    const onChanged = vi.fn();
    render(
      <ApiContext.Provider value={testApi({ undo: undo as never })}>
        <ToastProvider>
          <ImportReport report={lists} onChanged={onChanged} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const added = screen.getByRole("region", { name: "Added" });
    expect(within(added).getAllByRole("listitem")).toHaveLength(5);
    fireEvent.click(within(added).getByRole("button", { name: "+2 more" }));
    expect(within(added).getAllByRole("listitem")).toHaveLength(7);
    fireEvent.click(within(added).getAllByRole("button", { name: "Undo" })[1]!);
    await waitFor(() => expect(within(added).getByText("Undone")).toBeInTheDocument());
    expect(undo).toHaveBeenCalledWith("tok:Celeste");
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(within(added).getAllByRole("button", { name: "Undo" })).toHaveLength(6);
    expect(within(screen.getByRole("region", { name: "Matched to your library" })).queryByRole("button", { name: "Undo" })).toBeNull();
  });
});

describe("ImportReport inline ambiguous matches", () => {
  const heldReport: Report = {
    ...report,
    same: null,
    held: {
      token: "imp-1",
      title: "An imported name that fits more than one game",
      count: "2 to decide",
      skip: "Leave this row out",
      added: "Added",
      skipped: "Skipped",
      undo: "Undo",
      items: [
        {
          key: "hades",
          name: "Hades",
          title: 'Which game is "Hades" in your file?',
          detail: "2h",
          line: "Line 2",
          remember_scope: "name:hades",
          remember_label: "Every time for this name",
          candidates: [
            { appid: "1145360", name: "Hades", store: "Steam" },
            { appid: "epic:hades", name: "Hades", store: "Epic" },
          ],
        },
        {
          key: "doom",
          name: "DOOM",
          title: 'Which game is "DOOM" in your file?',
          detail: "1h",
          line: "Line 3",
          remember_scope: "name:doom",
          remember_label: "Every time for this name",
          candidates: [
            { appid: "379720", name: "DOOM", store: "Steam" },
            { appid: "gog:doom", name: "DOOM", store: "GOG" },
          ],
        },
      ],
    },
  };

  it("applies a picked copy inline with remember and undo, and skips another", async () => {
    const resolve = vi.fn()
      .mockResolvedValueOnce({ applied: true, toast: "Added hours to Hades.", undo: "tok-hades" })
      .mockResolvedValueOnce({ applied: false, toast: "Nothing was added.", undo: null });
    const undo = vi.fn(() => Promise.resolve(null));
    const onChanged = vi.fn();
    render(
      <ApiContext.Provider value={testApi({ resolveCsvImportMatch: resolve as never, undo: undo as never })}>
        <ToastProvider>
          <ImportReport report={heldReport} onChanged={onChanged} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const held = screen.getByRole("region", { name: "An imported name that fits more than one game" });
    fireEvent.click(within(held).getAllByRole("checkbox")[0]!);
    fireEvent.click(within(held).getByRole("button", { name: "Hades (Epic)" }));
    await waitFor(() => expect(within(held).getByText(/Added · Hades \(Epic\)/)).toBeInTheDocument());
    expect(resolve).toHaveBeenCalledWith("imp-1", "hades", "epic:hades", "name:hades");
    fireEvent.click(within(held).getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(undo).toHaveBeenCalledWith("tok-hades"));
    expect(within(held).getByRole("button", { name: "Hades (Epic)" })).toBeInTheDocument();
    fireEvent.click(within(held).getAllByRole("button", { name: "Leave this row out" })[1]!);
    await waitFor(() => expect(within(held).getByText("Skipped")).toBeInTheDocument());
    expect(resolve).toHaveBeenCalledWith("imp-1", "doom", "skip", null);
  });
});


