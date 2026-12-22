import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { ApiContext } from "../../api/context";
import type { ReactNode } from "react";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { FirstThree } from "./FirstThree";

async function usual() {
  window.history.replaceState(null, "", "/?scene=usual");
  const api = fixtureApi();
  const [copy, view] = await Promise.all([api.getFirstRunCopy(), api.getFirstRunView()]);
  return { copy, view, wrapper: ({ children }: { children: ReactNode }) => <ApiContext.Provider value={api}>{children}</ApiContext.Provider> };
}

const reorder = (view: FirstRunView, slot: number, appids: string[]): FirstRunView => {
  const t = view.first_three!;
  const all = t.picks.flatMap((p) => [p, ...p.alternates]);
  const options = appids.map((id) => all.find((o) => o.appid === id)!);
  const [head, ...rest] = options;
  const picks = t.picks.map((p, i) => (i === slot ? { ...p, ...head!, alternates: rest } : p));
  return { ...view, first_three: { ...t, picks } };
};

describe("FirstThree", () => {
  it("keeps the game a person swapped to when the picks reload, and never hands the same game to two slots", async () => {
    const { copy, view, wrapper } = await usual();
    const onFinish = vi.fn();
    const props = { copy, busy: false, onCountShown: () => undefined, onBack: () => undefined, onFinish };
    const { rerender } = render(<FirstThree {...props} view={view} />, { wrapper });
    const user = userEvent.setup();
    const t = view.first_three!;
    const chosen = t.picks[1]!.alternates[0]!;
    await user.click(screen.getByRole("button", { name: `Swap ${t.picks[1]!.name}` }));
    expect(screen.getByRole("heading", { name: chosen.name })).toBeInTheDocument();

    const lead = t.picks[1]!;
    rerender(<FirstThree {...props} view={reorder(view, 1, [lead.appid, ...t.picks[1]!.alternates.map((a) => a.appid).reverse()])} />);
    expect(screen.getByRole("heading", { name: chosen.name })).toBeInTheDocument();

    const dup = reorder(view, 0, [chosen.appid, ...t.picks[0]!.alternates.map((a) => a.appid)]);
    rerender(<FirstThree {...props} view={{ ...dup, first_three: { ...dup.first_three!, picks: dup.first_three!.picks } }} />);
    await user.click(screen.getByRole("button", { name: t.look_label }));
    const ids = onFinish.mock.calls[0]![0] as string[];
    expect(new Set(ids).size).toBe(ids.length);
  });
});
