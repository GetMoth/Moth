import { act, render, renderHook } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useCallback, useEffect, useSyncExternalStore, type ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { commandSig, inboxSig, useCommands, useInboxItems, useLayer, useShell, type Command, type InboxItem } from "./context";
import { ShellProvider } from "./ShellProvider";

const wrapper = ({ children }: { children: ReactNode }) => <ShellProvider>{children}</ShellProvider>;

const command = (id: string, label = id): Command => ({ id, label, run: () => {} });
const item = (id: string): InboxItem => ({ id, kind: "Out now", icon: "sparkle", title: `Game ${id}`, actions: [{ id: "open", label: "Open", icon: "arrow-right", run: () => {} }] });

function Commands({ k, list }: { k: string; list: Command[] }) {
  useCommands(k, list);
  return null;
}

function Items({ k, list }: { k: string; list: InboxItem[] }) {
  useInboxItems(k, list);
  return null;
}

function Ids({ children }: { children?: ReactNode }) {
  const shell = useShell();
  const subscribe = useCallback((fn: () => void) => {
    const offs = [shell.commands.subscribe(fn), shell.inboxItems.subscribe(fn)];
    return () => offs.forEach((off) => off());
  }, [shell]);
  const read = useCallback(() => `${shell.commands.snapshot().map((c) => c.id)}|${shell.inboxItems.snapshot().map((i) => i.id)}`, [shell]);
  const text = useSyncExternalStore(subscribe, read);
  return (
    <>
      <output data-testid="ids">{text}</output>
      {children}
    </>
  );
}

const A = [command("a1"), command("a2")];
const B = [command("b1")];
const ITEMS = [item("1"), item("2")];

describe("useShell", () => {
  it("throws outside a ShellProvider", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    expect(() => renderHook(() => useShell())).toThrow("useShell() must be used inside <ShellProvider>.");
    vi.restoreAllMocks();
  });
});

describe("signatures", () => {
  it("change with the visible fields only", () => {
    const base = { ...command("a"), sub: "s", hint: "h", icon: "x", keywords: ["k"] };
    expect(commandSig(base)).not.toBe(commandSig({ ...base, icon: "y" }));
    expect(commandSig(base)).not.toBe(commandSig({ ...base, keywords: ["j"] }));
    expect(commandSig(base)).toBe(commandSig({ ...base, run: () => undefined }));
    const it = item("x");
    const act = it.actions[0]!;
    expect(inboxSig(it)).toBe(inboxSig({ ...it, actions: [{ ...act, run: () => undefined }] }));
    for (const changed of [{ ...it, sub: "t" }, { ...it, icon: "y" }, { ...it, tone: "warn" }, { ...it, actions: [{ ...act, label: "Go" }] }, { ...it, actions: [{ ...act, icon: "z" }] }, { ...it, actions: [{ ...act, primary: true }] }]) {
      expect(inboxSig(changed)).not.toBe(inboxSig(it));
    }
  });
});

describe("useCommands", () => {
  it("registers under its key and unregisters on unmount", () => {
    const view = render(<Ids><Commands k="screen" list={A} /></Ids>, { wrapper });
    expect(view.getByTestId("ids").textContent).toBe("a1,a2|");
    view.rerender(<Ids />);
    expect(view.getByTestId("ids").textContent).toBe("|");
  });

  it("merges keys and drops only the unmounted one", () => {
    const view = render(<Ids><Commands k="a" list={A} /><Commands k="b" list={B} /></Ids>, { wrapper });
    expect(view.getByTestId("ids").textContent).toBe("a1,a2,b1|");
    view.rerender(<Ids><Commands k="a" list={A} /></Ids>);
    expect(view.getByTestId("ids").textContent).toBe("a1,a2|");
  });
});

describe("handlers stay current", () => {
  it("a command and an inbox action run the latest closure even though nothing visible changed", () => {
    const first = vi.fn();
    const second = vi.fn();
    const probe: { shell: ReturnType<typeof useShell> | null } = { shell: null };
    function Grab() {
      const shell = useShell();
      useEffect(() => {
        probe.shell = shell;
      });
      return null;
    }
    const withRun = (run: () => void) => [{ ...command("c"), run }];
    const withAction = (run: () => void): InboxItem[] => [{ ...item("1"), actions: [{ id: "open", label: "Open", icon: "x", run }] }];
    const tree = (a: () => void) => (
      <>
        <Grab />
        <Commands k="k" list={withRun(a)} />
        <Items k="k" list={withAction(a)} />
      </>
    );
    const view = render(tree(first), { wrapper });
    view.rerender(tree(second));
    probe.shell!.commands.snapshot()[0]!.run();
    probe.shell!.inboxItems.snapshot()[0]!.actions[0]!.run();
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledTimes(2);
  });
});

describe("displayed fields stay current", () => {
  it("a changed sub, icon and action label reach the registry, while new closures alone cause no notification", () => {
    const probe: { shell: ReturnType<typeof useShell> | null } = { shell: null };
    function Grab() {
      const shell = useShell();
      useEffect(() => {
        probe.shell = shell;
      });
      return null;
    }
    const mk = (sub: string, icon: string, label: string): InboxItem[] => [{ ...item("1"), sub, icon, actions: [{ id: "open", label, icon: "x", run: () => {} }] }];
    const cmds = (sub: string, icon: string): Command[] => [{ ...command("c"), sub, icon, run: () => {} }];
    const tree = (a: string, b: string, c: string) => (
      <>
        <Grab />
        <Items k="k" list={mk(a, b, c)} />
        <Commands k="k" list={cmds(a, b)} />
      </>
    );
    const view = render(tree("one", "star", "Open"), { wrapper });
    const notified = vi.fn();
    const off = probe.shell!.inboxItems.subscribe(notified);
    view.rerender(tree("one", "star", "Open"));
    view.rerender(tree("one", "star", "Open"));
    expect(notified).not.toHaveBeenCalled();
    view.rerender(tree("two", "moon", "Play"));
    const got = probe.shell!.inboxItems.snapshot()[0]!;
    expect([got.sub, got.icon, got.actions[0]!.label]).toEqual(["two", "moon", "Play"]);
    const cmd = probe.shell!.commands.snapshot()[0]!;
    expect([cmd.sub, cmd.icon]).toEqual(["two", "moon"]);
    off();
  });
});

describe("useInboxItems", () => {
  it("registers items and unregisters on unmount", () => {
    const view = render(<Ids><Items k="probe" list={ITEMS} /></Ids>, { wrapper });
    expect(view.getByTestId("ids").textContent).toBe("|1,2");
    view.rerender(<Ids />);
    expect(view.getByTestId("ids").textContent).toBe("|");
  });
});

describe("useLayer", () => {
  function Layer({ open, close }: { open: boolean; close: () => void }) {
    useLayer("inbox", open, close);
    return null;
  }

  it("closes the topmost open layer on Escape, using the latest close callback", async () => {
    const user = userEvent.setup();
    const first = vi.fn();
    const second = vi.fn();
    const view = render(<Layer open close={first} />, { wrapper });
    view.rerender(<Layer open close={second} />);
    await user.keyboard("{Escape}");
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledTimes(1);
  });

  it("registers only while open and releases on unmount", async () => {
    const user = userEvent.setup();
    const close = vi.fn();
    const view = render(<Layer open={false} close={close} />, { wrapper });
    await user.keyboard("{Escape}");
    expect(close).not.toHaveBeenCalled();
    view.rerender(<Layer open close={close} />);
    view.unmount();
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });
    expect(close).not.toHaveBeenCalled();
  });
});
