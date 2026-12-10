import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TOAST_MS, TOAST_UNDO_MS, ToastProvider } from "./Toast";
import { useToast, useToastUndo } from "./toast-context";

function Trigger({ undo }: { undo?: () => void }) {
  const toast = useToast();
  return <button onClick={() => toast("Moved to Up next.", undo ? { undo } : undefined)}>go</button>;
}

afterEach(() => vi.useRealTimers());

describe("Toast", () => {
  it("shows a message with Undo, which runs the undo and dismisses", async () => {
    const undo = vi.fn();
    const user = userEvent.setup();
    render(<ToastProvider><Trigger undo={undo} /></ToastProvider>);
    await user.click(screen.getByText("go"));
    expect(screen.getByRole("status")).toHaveTextContent("Moved to Up next.");
    await user.click(screen.getByRole("button", { name: "Undo" }));
    expect(undo).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("has no Undo without a snapshot, and dismisses on the cross", async () => {
    const user = userEvent.setup();
    render(<ToastProvider><Trigger /></ToastProvider>);
    await user.click(screen.getByText("go"));
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("runs its one action and dismisses", async () => {
    const run = vi.fn();
    const user = userEvent.setup();
    function Act() {
      const toast = useToast();
      return <button onClick={() => toast("Hades closed right after starting.", { action: { label: "Use a timer instead", run } })}>fail</button>;
    }
    render(<ToastProvider><Act /></ToastProvider>);
    await user.click(screen.getByText("fail"));
    await user.click(screen.getByRole("button", { name: "Use a timer instead" }));
    expect(run).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("goes away by itself after six seconds", () => {
    vi.useFakeTimers();
    render(<ToastProvider><Trigger /></ToastProvider>);
    act(() => screen.getByText("go").click());
    expect(screen.getByRole("status")).toBeInTheDocument();
    act(() => { vi.advanceTimersByTime(TOAST_MS - 1); });
    expect(screen.getByRole("status")).toBeInTheDocument();
    act(() => { vi.advanceTimersByTime(2); });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("replaces an earlier toast", async () => {
    const user = userEvent.setup();
    function Two() {
      const toast = useToast();
      return (<><button onClick={() => toast("first")}>a</button><button onClick={() => toast("second")}>b</button></>);
    }
    render(<ToastProvider><Two /></ToastProvider>);
    await user.click(screen.getByText("a"));
    await user.click(screen.getByText("b"));
    expect(screen.getAllByRole("status")).toHaveLength(1);
    expect(screen.getByRole("status")).toHaveTextContent("second");
  });
});

describe("Undo while a toast shows", () => {
  function Probe({ onReady }: { onReady: (toast: ReturnType<typeof useToast>, undo: ReturnType<typeof useToastUndo>) => void }) {
    onReady(useToast(), useToastUndo());
    return null;
  }

  it("runs the toast's Undo once and dismisses it; with none showing it answers false", () => {
    let toast!: ReturnType<typeof useToast>;
    let undo!: ReturnType<typeof useToastUndo>;
    render(
      <ToastProvider>
        <Probe onReady={(t, u) => ((toast = t), (undo = u))} />
      </ToastProvider>,
    );
    const run = vi.fn();
    expect(undo()).toBe(false);
    act(() => toast("Added.", { undo: run }));
    expect(screen.getByRole("status")).toHaveTextContent("Added.");
    let answered = false;
    act(() => void (answered = undo()));
    expect(answered).toBe(true);
    expect(run).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("status")).toBeNull();
    expect(undo()).toBe(false);
  });

  it("a toast with no Undo is not undoable", () => {
    let toast!: ReturnType<typeof useToast>;
    let undo!: ReturnType<typeof useToastUndo>;
    render(
      <ToastProvider>
        <Probe onReady={(t, u) => ((toast = t), (undo = u))} />
      </ToastProvider>,
    );
    act(() => toast("Saved."));
    expect(undo()).toBe(false);
    expect(screen.getByRole("status")).toBeInTheDocument();
  });
});

describe("Toast with Undo", () => {
  it("waits longer, holds while pointed at, and Ctrl+Z undoes it", () => {
    vi.useFakeTimers();
    const undo = vi.fn();
    render(<ToastProvider><Trigger undo={undo} /></ToastProvider>);
    act(() => screen.getByText("go").click());
    act(() => { vi.advanceTimersByTime(TOAST_MS + 1); });
    expect(screen.getByRole("status")).toBeInTheDocument();
    fireEvent.mouseEnter(screen.getByRole("status"));
    act(() => { vi.advanceTimersByTime(TOAST_UNDO_MS * 2); });
    expect(screen.getByRole("status")).toBeInTheDocument();
    fireEvent.mouseLeave(screen.getByRole("status"));
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(undo).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("status")).toBeNull();
  });
});
