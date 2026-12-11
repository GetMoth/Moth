import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import { mountPad } from "../pad/padHarness";
import { DISCORD_URL } from "./feedbackLinks";
import { WhatsNewDialog } from "./WhatsNewDialog";

const openLink = vi.fn<(url: string) => Promise<void>>(async () => {});
vi.mock("../api", () => ({ useApi: () => ({ openLink }) }));
vi.mock("../components/toast-context", () => ({ useToast: () => () => {} }));

const flat: ReleaseNotes = { version: "0.2.0", date: "2026-11-01", summary: "Fixes and a new look.", changes: ["Faster start.", "Fewer crashes.", "Steam without a key."] };
const sectioned: ReleaseNotes = {
  ...flat,
  sections: [
    { title: "Speed", changes: ["Faster start.", "Fewer crashes."] },
    { title: "Steam", changes: ["Steam without a key."] },
  ],
};

/** jsdom has no layout: give the dialog body a height, a content height and a scroll position, and record scroll steps. */
function layout(body: HTMLElement, { client = 300, content = 900, top = 0 } = {}) {
  Object.defineProperty(body, "clientHeight", { configurable: true, value: client });
  Object.defineProperty(body, "scrollHeight", { configurable: true, value: content });
  body.scrollTop = top;
  const scrollBy = vi.fn();
  body.scrollBy = scrollBy as unknown as HTMLElement["scrollBy"];
  return scrollBy;
}

function bodyOf(dialog: HTMLElement) {
  return dialog.querySelector<HTMLElement>(".dialog-body")!;
}

describe("What's new", () => {
  it("draws each section under its heading when the notes have sections", () => {
    render(<WhatsNewDialog notes={sectioned} onClose={() => {}} />);
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveClass("wn-dialog");
    const secs = dialog.querySelectorAll("section.wn-sec");
    expect(secs).toHaveLength(2);
    expect(within(secs[0] as HTMLElement).getByRole("heading", { level: 3, name: "Speed" })).toHaveClass("wn-sec-h");
    expect(within(secs[0] as HTMLElement).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Faster start.", "Fewer crashes."]);
    expect(within(secs[1] as HTMLElement).getByText("Steam without a key.")).toBeInTheDocument();
    expect(dialog.querySelectorAll('[data-row="notes-changes"]')).toHaveLength(2);
    expect(dialog.querySelector('[data-row="notes-summary"]')).toHaveTextContent("Fixes and a new look.");
  });

  it("draws one flat list when there are no sections", () => {
    render(<WhatsNewDialog notes={{ ...flat, sections: [] }} onClose={() => {}} />);
    const dialog = screen.getByRole("dialog");
    expect(dialog.querySelector("section")).toBeNull();
    expect(screen.queryByRole("heading", { level: 3 })).toBeNull();
    const lists = dialog.querySelectorAll('ul.wn-list[data-row="notes-changes"]');
    expect(lists).toHaveLength(1);
    expect(within(lists[0] as HTMLElement).getAllByRole("listitem")).toHaveLength(3);
  });

  it("keeps the English notes left-to-right in a right-to-left app and draws a repeated line twice", () => {
    render(<WhatsNewDialog notes={{ ...flat, changes: ["Same line.", "Same line."], sections: [{ title: "Speed", changes: ["Same line."] }, { title: "Speed", changes: ["Same line."] }] }} onClose={() => {}} />);
    const dialog = screen.getByRole("dialog");
    for (const el of dialog.querySelectorAll(".wn-summary, .wn-sec-h, .wn-list")) {
      expect(el).toHaveAttribute("dir", "ltr");
      expect(el).toHaveAttribute("lang", "en");
    }
    expect(dialog.querySelectorAll("section.wn-sec")).toHaveLength(2);
    expect(within(dialog).getAllByRole("listitem")).toHaveLength(2);
  });

  it("marks the body for the bottom fade only while more is below", () => {
    render(<WhatsNewDialog notes={flat} onClose={() => {}} />);
    const body = bodyOf(screen.getByRole("dialog"));
    expect(body).not.toHaveAttribute("data-more");
    layout(body, { client: 300, content: 900, top: 0 });
    fireEvent.scroll(body);
    expect(body).toHaveAttribute("data-more");
    body.scrollTop = 600;
    fireEvent.scroll(body);
    expect(body).not.toHaveAttribute("data-more");
  });

  it("arrow keys scroll a long body a step without moving focus off Close", () => {
    render(<WhatsNewDialog notes={sectioned} onClose={() => {}} />);
    const dialog = screen.getByRole("dialog");
    const close = within(dialog).getByRole("button", { name: "Close" });
    close.focus();
    const scrollBy = layout(bodyOf(dialog), { client: 300, content: 900, top: 0 });
    const down = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true });
    act(() => void close.dispatchEvent(down));
    expect(down.defaultPrevented).toBe(true);
    expect(scrollBy).toHaveBeenCalledTimes(1);
    expect(scrollBy.mock.calls[0]![0]).toMatchObject({ top: 180 });
    expect(document.activeElement).toBe(close);
    const up = new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true });
    act(() => void close.dispatchEvent(up));
    expect(up.defaultPrevented).toBe(false);
    expect(scrollBy).toHaveBeenCalledTimes(1);
  });

  it("leaves arrow keys alone at the end and when the body fits", () => {
    render(<WhatsNewDialog notes={flat} onClose={() => {}} />);
    const body = bodyOf(screen.getByRole("dialog"));
    const atEnd = layout(body, { client: 300, content: 900, top: 600 });
    const down = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true });
    act(() => void document.body.dispatchEvent(down));
    expect(down.defaultPrevented).toBe(false);
    expect(atEnd).not.toHaveBeenCalled();
    const fits = layout(body, { client: 300, content: 300, top: 0 });
    const again = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true });
    act(() => void document.body.dispatchEvent(again));
    expect(again.defaultPrevented).toBe(false);
    expect(fits).not.toHaveBeenCalled();
  });

  it("the D-pad scrolls a long body with focus kept on Close, and A and B still answer", () => {
    const onClose = vi.fn();
    const m = mountPad(<WhatsNewDialog notes={sectioned} onClose={onClose} />);
    const dialog = screen.getByRole("dialog");
    const close = within(dialog).getByRole("button", { name: "Close" });
    close.focus();
    const body = bodyOf(dialog);
    const scrollBy = layout(body, { client: 300, content: 900, top: 0 });
    m.press("down");
    expect(scrollBy).toHaveBeenCalledTimes(1);
    expect(scrollBy.mock.calls[0]![0]).toMatchObject({ top: 180 });
    expect(document.activeElement).toBe(close);
    body.scrollTop = 600;
    m.press("down");
    m.press("up");
    expect(scrollBy).toHaveBeenCalledTimes(2);
    expect(scrollBy.mock.calls[1]![0]).toMatchObject({ top: -180 });
    expect(document.activeElement).toBe(close);
    m.press("a");
    expect(onClose).toHaveBeenCalledTimes(1);
    m.press("b");
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  const themed = (theme: string): ReleaseNotes => ({
    ...flat,
    sections: [
      { title: "New theme", theme, changes: ["Faster start.", "Fewer crashes."] },
      { title: "Steam", changes: ["Steam without a key."] },
    ],
  });

  it("shows a section's theme card beside it, playing, on a soft surface", () => {
    render(<WhatsNewDialog notes={themed("reef")} onClose={() => {}} />);
    const [withPic, plain] = Array.from(screen.getByRole("dialog").querySelectorAll<HTMLElement>("section.wn-sec"));
    expect(withPic).toHaveAttribute("data-pic");
    const img = withPic!.querySelector("img.wn-pic")!;
    expect(img.getAttribute("src")).toMatch(/reef\.loop\.webp/);
    expect(img).toHaveAttribute("alt", "");
    expect(within(withPic!).getByRole("heading", { level: 3, name: "New theme" })).toBeInTheDocument();
    expect(plain).not.toHaveAttribute("data-pic");
    expect(plain!.querySelector("img")).toBeNull();
  });

  for (const theme of ["halloween", "constructor", "toString", "__proto__"])
    it(`an unknown theme (${theme}) shows no picture and the section reads as usual`, () => {
      const { unmount } = render(<WhatsNewDialog notes={themed(theme)} onClose={() => {}} />);
      const sec = screen.getByRole("dialog").querySelector<HTMLElement>("section.wn-sec")!;
      expect(sec).not.toHaveAttribute("data-pic");
      expect(sec.querySelector("img")).toBeNull();
      expect(within(sec).getAllByRole("listitem")).toHaveLength(2);
      unmount();
    });

  for (const [what, attr, value] of [
    ["reduced motion", "motion", "reduce"],
    ["the lite tier", "perf", "lite"],
  ] as const)
    it(`${what} shows the still card instead of the loop`, () => {
      document.documentElement.dataset[attr] = value;
      try {
        render(<WhatsNewDialog notes={themed("reef")} onClose={() => {}} />);
        const src = screen.getByRole("dialog").querySelector("img.wn-pic")!.getAttribute("src")!;
        expect(src).toMatch(/reef\.webp/);
        expect(src).not.toMatch(/loop/);
      } finally {
        delete document.documentElement.dataset[attr];
      }
    });

  it("draws no empty summary, list or date, and says there is nothing to show when the notes are empty", () => {
    const { unmount } = render(<WhatsNewDialog notes={{ version: "0.2.0", date: "", summary: "", changes: [] }} confirm="Update" onConfirm={() => {}} onClose={() => {}} />);
    const dialog = screen.getByRole("dialog");
    expect(dialog.querySelector(".dialog-kicker")).toBeNull();
    expect(dialog.querySelector('[data-row="notes-summary"]')).toBeNull();
    expect(dialog.querySelector('[data-row="notes-changes"]')).toBeNull();
    expect(dialog.querySelector('[data-row="notes-empty"]')?.textContent).toBe("This version has no release notes.");
    expect(within(dialog).getByRole("button", { name: "Update" })).toBeInTheDocument();
    unmount();
    render(<WhatsNewDialog notes={{ ...flat, summary: "" }} onClose={() => {}} />);
    const some = screen.getByRole("dialog");
    expect(some.querySelector('[data-row="notes-summary"]')).toBeNull();
    expect(some.querySelector('[data-row="notes-empty"]')).toBeNull();
    expect(within(some).getAllByRole("listitem")).toHaveLength(3);
  });

  it("asks for feedback with Discord and GitHub after an update, and not before an install", () => {
    const { unmount } = render(<WhatsNewDialog notes={flat} onClose={() => {}} />);
    const line = screen.getByRole("dialog").querySelector('[data-row="feedback"]')!;
    expect(line).toHaveTextContent("Trying 0.2.0? Tell us what felt rough");
    fireEvent.click(within(line as HTMLElement).getByRole("button", { name: /Discord/ }));
    expect(openLink).toHaveBeenCalledWith(DISCORD_URL);
    unmount();
    render(<WhatsNewDialog notes={flat} confirm="Update" onConfirm={() => {}} onClose={() => {}} />);
    expect(screen.getByRole("dialog").querySelector('[data-row="feedback"]')).toBeNull();
  });
});
