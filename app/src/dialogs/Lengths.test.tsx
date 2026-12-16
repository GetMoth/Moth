import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { MainTimeEntry } from "../bindings/MainTimeEntry";
import type { TonightView } from "../bindings/TonightView";
import noLength from "../api/fixtures/tonight/no-length.json";
import { MainTime } from "../screens/card/OverviewTab";
import { renderApp } from "../testApp";

const view = noLength as unknown as TonightView;
const missing = view.plan.no_length_games;

async function queueStrip() {
  const strips = await screen.findAllByTestId("no-length");
  return strips[0]!;
}

describe("Plan's line for queued games with no length", () => {
  it("says how many games are off the timeline and offers Type lengths", async () => {
    renderApp("tonight", { getTonightView: () => Promise.resolve(structuredClone(view)) });
    const strip = await queueStrip();
    expect(strip).toHaveTextContent("2 games have no length yet, so they aren't on the timeline.");
    expect(within(strip).getByRole("button", { name: "Type lengths" })).toBeInTheDocument();
    expect(within(strip).queryByRole("button", { name: "Add an IGDB key" })).toBeNull();
  });

  it("Type lengths lists the queued games with no length and saves each typed main story time like the card", async () => {
    const user = userEvent.setup();
    const setMainTime = vi.fn(() => Promise.resolve({ toast: "Saved", undo: null } as never));
    renderApp("tonight", { getTonightView: () => Promise.resolve(structuredClone(view)), setMainTime });
    await user.click(within(await queueStrip()).getByRole("button", { name: "Type lengths" }));
    const dialog = await screen.findByRole("dialog", { name: "Type game lengths" });
    const rows = within(dialog).getAllByRole("listitem");
    expect(rows).toHaveLength(missing.length);
    expect(rows[0]).toHaveTextContent(missing[0]!.name);
    expect(rows[0]).toHaveTextContent(missing[0]!.sub);
    expect(missing[0]!.sub).toMatch(/^No length yet · /);
    const save = within(dialog).getByRole("button", { name: "Save" });
    expect(save).toBeDisabled();
    await user.type(within(dialog).getByLabelText(`${missing[1]!.name}, main story hours`), "28");
    expect(within(dialog).getByRole("button", { name: "Save 1 length" })).toBeEnabled();
    await user.type(within(dialog).getByLabelText(`${missing[0]!.name}, main story hours`), "abc");
    expect(within(dialog).getByRole("alert")).toHaveTextContent("That isn't a number of hours.");
    expect(within(dialog).getByRole("button", { name: "Save 1 length" })).toBeDisabled();
    await user.clear(within(dialog).getByLabelText(`${missing[0]!.name}, main story hours`));
    await user.type(within(dialog).getByLabelText(`${missing[0]!.name}, main story hours`), "12,5");
    await user.click(within(dialog).getByRole("button", { name: "Save 2 lengths" }));
    await waitFor(() => expect(setMainTime).toHaveBeenCalledTimes(2));
    expect(setMainTime).toHaveBeenCalledWith(missing[0]!.appid, 12.5);
    expect(setMainTime).toHaveBeenCalledWith(missing[1]!.appid, 28);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Type game lengths" })).toBeNull());
  });
});

describe("the card's main story box", () => {
  const empty: MainTimeEntry = { label: "Main story", hours: null, hint: "HowLongToBeat refused the request. Moth uses IGDB meanwhile." };

  it("with no length is its own box: why, the hours with h and Save, and no IGDB key ask", async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();
    render(<MainTime entry={empty} onSave={onSave} />);
    const box = screen.getByTestId("main-time");
    expect(box).toHaveAttribute("data-empty", "true");
    expect(within(box).getByText("No length yet")).toBeInTheDocument();
    expect(within(box).getByText(empty.hint!)).toBeInTheDocument();
    expect(within(box).getByText("h")).toBeInTheDocument();
    expect(within(box).queryByRole("button", { name: "add an IGDB key" })).toBeNull();
    await user.type(within(box).getByLabelText("Main story"), "14");
    await user.click(within(box).getByRole("button", { name: "Save" }));
    expect(onSave).toHaveBeenCalledWith(14);
  });

  it("with a typed length keeps today's one-line layout", () => {
    render(<MainTime entry={{ label: "Main story", hours: 12, hint: null }} onSave={vi.fn()} />);
    const box = screen.getByTestId("main-time");
    expect(box).not.toHaveAttribute("data-empty");
    expect(screen.queryByText("No length yet")).toBeNull();
    expect(screen.getByLabelText("Main story")).toHaveValue("12");
  });
});
