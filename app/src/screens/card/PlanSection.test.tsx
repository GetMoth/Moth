import userEvent from "@testing-library/user-event";
import type { PlanSection as PlanSectionView } from "../../bindings/PlanSection";
import type { CardMutations as CardMutationsT } from "./useCardMutations";
const cardFixtures = import.meta.glob("../../api/fixtures/cards/*.json", { eager: true, import: "default" });
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { PlanSection as Plan } from "../../bindings/PlanSection";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { PlanSection } from "./PlanSection";
import type { CardMutations } from "./useCardMutations";

function host(api: MothApi, toast: (m: string) => void, children: React.ReactNode) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
}

const openGoal = () => fireEvent.click(screen.getAllByRole("button", { name: /Set a goal|Change/ })[0]!);

describe("Finish by", () => {
  const plan: Plan = { status_label: "On track", tone: "ok", slots: [], finish_by: "2026-11-01", finish_by_chips: [], week_choices: [], late: null, goal: { active: null, modes: [], lengths: [] } } as unknown as Plan;
  it("commits on blur, not on every change", () => {
    const setDue = vi.fn();
    host(fixtureApi(), vi.fn(), <PlanSection plan={plan} mutations={{ setDue, setPin: vi.fn(), moveToFront: vi.fn() } as unknown as CardMutations} />);
    openGoal();
    const input = screen.getByLabelText("Finish by");
    fireEvent.change(input, { target: { value: "2026-12-01" } });
    expect(setDue).not.toHaveBeenCalled();
    fireEvent.blur(input);
    expect(setDue).toHaveBeenCalledExactlyOnceWith("2026-12-01");
  });
  it("commits on Enter", () => {
    const setDue = vi.fn();
    host(fixtureApi(), vi.fn(), <PlanSection plan={plan} mutations={{ setDue, setPin: vi.fn(), moveToFront: vi.fn() } as unknown as CardMutations} />);
    openGoal();
    const input = screen.getByLabelText("Finish by");
    fireEvent.change(input, { target: { value: "2026-12-02" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(setDue).toHaveBeenCalledExactlyOnceWith("2026-12-02");
  });
  it("flushes a picked date when the section unmounts before blur", () => {
    const setDue = vi.fn();
    const view = host(fixtureApi(), vi.fn(), <PlanSection plan={plan} mutations={{ setDue, setPin: vi.fn(), moveToFront: vi.fn() } as unknown as CardMutations} />);
    openGoal();
    fireEvent.change(screen.getByLabelText("Finish by"), { target: { value: "2026-12-03" } });
    view.unmount();
    expect(setDue).toHaveBeenCalledExactlyOnceWith("2026-12-03");
  });

  it("does not commit twice when Enter already committed", () => {
    const setDue = vi.fn();
    const view = host(fixtureApi(), vi.fn(), <PlanSection plan={plan} mutations={{ setDue, setPin: vi.fn(), moveToFront: vi.fn() } as unknown as CardMutations} />);
    openGoal();
    const input = screen.getByLabelText("Finish by");
    fireEvent.change(input, { target: { value: "2026-12-04" } });
    fireEvent.keyDown(input, { key: "Enter" });
    view.unmount();
    expect(setDue).toHaveBeenCalledExactlyOnceWith("2026-12-04");
  });
});

describe("PlanSection: before a release", () => {
  const cardPlan = (scene: string) => (cardFixtures as Record<string, { overview: { plan: PlanSectionView } }>)[`../../api/fixtures/cards/${scene}.json`]!.overview.plan;
  const muts = (over: Partial<CardMutationsT> = {}) => ({ setDue: vi.fn(), setPin: vi.fn(), moveToFront: vi.fn(), setRelease: vi.fn(), releaseSeen: vi.fn(), ...over }) as unknown as CardMutationsT;

  it("lists wishlist games with their verdict and picks one, an undated one included", async () => {
    const m = muts();
    host(fixtureApi(), vi.fn(), <PlanSection plan={cardPlan("release-pick")} mutations={m} />);
    openGoal();
    await userEvent.click(screen.getByRole("radio", { name: "Before a release" }));
    expect(screen.getByRole("radio", { name: /Silksong Sea of Sorrow/ })).toBeEnabled();
    expect(screen.getByText("28 days to spare")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: /Slay the Spire 2/ }));
    expect(m.setRelease).toHaveBeenCalledWith("2868840");
  });

  it("picks a release with no date yet: the goal waits for its date", async () => {
    const m = muts();
    host(fixtureApi(), vi.fn(), <PlanSection plan={cardPlan("release-pick")} mutations={m} />);
    openGoal();
    await userEvent.click(screen.getByRole("radio", { name: "Before a release" }));
    await userEvent.click(screen.getByRole("radio", { name: /Silksong Sea of Sorrow/ }));
    expect(m.setRelease).toHaveBeenCalledWith("1030300");
  });

  it("reads as a sentence once chosen, with Change back to the list and Clear", async () => {
    const m = muts();
    host(fixtureApi(), vi.fn(), <PlanSection plan={cardPlan("release-chosen")} mutations={m} />);
    openGoal();
    expect(screen.getByText("Before Slay the Spire 2")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(m.setDue).toHaveBeenCalledWith(null);
    await userEvent.click(screen.getByRole("button", { name: "Change" }));
    expect(screen.getByRole("radio", { name: /Hades II DLC/ })).toBeInTheDocument();
  });

  it("an active goal links to Tonight's goals with the Rust label", () => {
    const base = cardPlan("release-chosen");
    const plan = { ...base, goal: { ...base.goal, active: { mode_label: "Finish my run", by_label: "3 Oct", fraction: 0.2, stats: [], verdict: "", tone: "plain", open_label: "Open in Plan" } } } as unknown as Plan;
    host(fixtureApi(), vi.fn(), <PlanSection plan={plan} mutations={muts()} />);
    expect(screen.getByRole("button", { name: /Open in Plan/ })).toBeInTheDocument();
  });

  it("says a moved date once and marks it seen", () => {
    const m = muts();
    const plan = cardPlan("release-moved");
    const view = host(fixtureApi(), vi.fn(), <PlanSection plan={plan} mutations={m} />);
    expect(screen.getByRole("status")).toHaveTextContent(/Finish by moved with it/);
    view.rerender(<></>);
    expect(m.releaseSeen).toHaveBeenCalledTimes(1);
  });

  it("marks a release that lost its date and keeps the date", () => {
    host(fixtureApi(), vi.fn(), <PlanSection plan={cardPlan("release-nodate")} mutations={muts()} />);
    openGoal();
    expect(screen.getByText("5 Nov")).toBeInTheDocument();
    expect(screen.getByText("Slay the Spire 2 has no date now")).toBeInTheDocument();
  });
});
