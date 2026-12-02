import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { DisplayContext } from "../../shell/display";
import { ShellProvider } from "../../shell/ShellProvider";
import { Rewind } from "./Rewind";

function Opener() {
  const { openRewind, rewindScope } = useShell();
  return (
    <>
      <button onClick={() => openRewind({ kind: "year", year: 2026 })}>open</button>
      <span data-testid="scope">{rewindScope ? "open" : "closed"}</span>
    </>
  );
}

async function openTv(tv = true) {
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <DisplayContext.Provider value={{ mode: tv ? "tv" : "desktop", setMode: () => {}, tv, deck: false }}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <Opener />
            <Rewind onSupport={() => {}} />
          </ShellProvider>
        </ToastProvider>
      </DisplayContext.Provider>
    </ApiContext.Provider>,
  );
  await userEvent.click(screen.getByText("open"));
  await screen.findByRole("dialog", { name: "Monthly recap" });
}

const key = (k: string) => fireEvent.keyDown(window, { key: k });
const label = (text: string) => screen.getByText(text);

beforeEach(() => vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null));
afterEach(() => vi.restoreAllMocks());

describe("Rewind TV controller actions through the keymap", () => {
  it("A goes on, B goes back, and B on the first chapter closes", async () => {
    await openTv();
    key("Enter");
    expect(label("Top game · 02 / 17")).toBeInTheDocument();
    key("Backspace");
    expect(label("This year · 01 / 17")).toBeInTheDocument();
    key("Backspace");
    expect(screen.getByTestId("scope")).toHaveTextContent("closed");
  });

  it("X pauses and resumes", async () => {
    await openTv();
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
    key("x");
    expect(screen.getByRole("button", { name: "Play recap" })).toBeInTheDocument();
    key("x");
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
  });

  it("LT and RT jump five chapters and stay inside the Rewind", async () => {
    await openTv();
    key("]");
    expect(label("Highlights · 06 / 17")).toBeInTheDocument();
    key("]");
    key("]");
    expect(label("Share · 16 / 17")).toBeInTheDocument();
    key("]");
    expect(label("The end · 17 / 17")).toBeInTheDocument();
    key("[");
    expect(label("Year on year · 12 / 17")).toBeInTheDocument();
    key("[");
    key("[");
    key("[");
    expect(label("This year · 01 / 17")).toBeInTheDocument();
  });
});

describe("Titles on a TV", () => {
  async function toTitles() {
    await openTv();
    await userEvent.click(screen.getByRole("button", { name: "Titles" }));
    await screen.findByRole("list");
  }
  const lead = () => document.querySelector(".rwc-ti-name")!.textContent;
  const rows = () => Array.from(document.querySelectorAll<HTMLElement>(".rwc-ti-row"));

  it("Down moves down the list and A brings that title to the lead", async () => {
    await toTitles();
    const first = lead();
    expect(rows()[0]).toHaveAttribute("data-focus");
    key("ArrowDown");
    key("ArrowDown");
    expect(rows()[2]).toHaveAttribute("data-focus");
    const picked = rows()[2]!.querySelector(".rwc-ti-rn")!.textContent;
    key("Enter");
    expect(lead()).toBe(picked);
    expect(document.body).toHaveTextContent(first!);
  });

  it("Down at the end of the list stays on the Titles chapter", async () => {
    await toTitles();
    for (let n = 0; n < 8; n++) key("ArrowDown");
    expect(screen.getByText(/Titles · \d+ \/ 17/)).toBeInTheDocument();
    expect(rows().at(-1)).toHaveAttribute("data-focus");
  });

  it("without a TV, Down still goes to the next chapter", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ x: 0, y: 0, left: 0, top: 0, right: 100, bottom: 40, width: 100, height: 40, toJSON: () => ({}) });
    await openTv(false);
    await userEvent.click(screen.getByRole("button", { name: "Titles" }));
    await screen.findByRole("list");
    key("ArrowDown");
    expect(screen.getByText(/What's coming up · \d+ \/ 17/)).toBeInTheDocument();
  });

  it("clicking a row brings it to the lead on any device", async () => {
    await openTv(false);
    await userEvent.click(screen.getByRole("button", { name: "Titles" }));
    await screen.findByRole("list");
    const pick = rows()[1]!.querySelector(".rwc-ti-rn")!.textContent;
    await userEvent.click(rows()[1]!.querySelector("button")!);
    expect(lead()).toBe(pick);
  });
});

describe("the end card", () => {
  it("focuses Play again", async () => {
    await openTv();
    for (const k of ["]", "]", "]", "]"]) key(k);
    expect(screen.getByRole("button", { name: "Play again" })).toHaveFocus();
  });
});
