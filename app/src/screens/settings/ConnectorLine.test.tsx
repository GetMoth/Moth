import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ConnectorLine } from "../../bindings/ConnectorLine";
import { handleOk } from "./handle";
import { ConnectorLineView } from "./ConnectorLine";

const base: ConnectorLine = { state: "connected", icon: "check-circle", tone: "good", text: "48 games · Synced 2 min ago", action: null, sync_now: false, why: null, inbox: null };
const reconnect: ConnectorLine = { ...base, state: "login_expired", tone: "late", text: "Login ran out", action: { kind: "reconnect", label: "Reconnect" } };

describe("the shared connector line", () => {
  it("shows the words and tone of its state", () => {
    render(<ConnectorLineView line={base} onAction={vi.fn()} />);
    const line = screen.getByText("48 games · Synced 2 min ago").closest(".st-line");
    expect(line?.getAttribute("data-state")).toBe("connected");
    expect(line?.getAttribute("data-tone")).toBe("good");
  });

  it("lights only the Reconnect it is told is first, and reports what was pressed", async () => {
    const onAction = vi.fn();
    const { rerender } = render(<ConnectorLineView line={reconnect} lit onAction={onAction} />);
    const lit = screen.getByRole("button", { name: "Reconnect" });
    expect(lit.className).toContain("btn-primary");
    await userEvent.click(lit);
    expect(onAction).toHaveBeenCalledWith("reconnect");
    rerender(<ConnectorLineView line={reconnect} onAction={onAction} />);
    expect(screen.getByRole("button", { name: "Reconnect" }).className).not.toContain("btn-primary");
  });

  it("offers Refresh only on a stale line, and opens and closes the Why popover with Escape", async () => {
    const onSyncNow = vi.fn();
    const why = { button: "Why?", title: "Turned off", body: "The maker asked us to pause it." };
    render(<ConnectorLineView line={{ ...base, sync_now: true, why }} onAction={vi.fn()} onSyncNow={onSyncNow} />);
    await userEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(onSyncNow).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Why?" }));
    expect(screen.getByRole("note").textContent).toContain("The maker asked us to pause it.");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("note")).toBeNull();
  });
});

describe("the handle rule", () => {
  it("takes 3 to 30 letters, numbers, dots and underscores and no edge dot", () => {
    expect(handleOk("mira_99", 3, 30)).toBe(true);
    expect(handleOk("@Mira.Plays", 3, 30)).toBe(true);
    expect(handleOk("ab", 3, 30)).toBe(false);
    expect(handleOk("a".repeat(31), 3, 30)).toBe(false);
    expect(handleOk("mira-99", 3, 30)).toBe(false);
    expect(handleOk(".mira", 3, 30)).toBe(false);
  });
});
