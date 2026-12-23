import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { RewindView } from "../../bindings/RewindView";
import { setCoverUrls } from "../../components/coverImage";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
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

function setup(patch: (v: RewindView) => RewindView = (v) => v) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    getRewindView: vi.fn((scope) => base.getRewindView(scope).then(patch)),
    saveShareImage: vi.fn(() => Promise.resolve({ saved: true, path: null })),
    copyShareImage: vi.fn(() => Promise.resolve()),
  };
  const onSupport = vi.fn();
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="year">
          <Opener />
          <Rewind onSupport={onSupport} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return { api, onSupport };
}

const five = (v: RewindView): RewindView => ({ ...v, chapters: [v.chapters[0]!, v.chapters[1]!, v.chapters[2]!, v.chapters[3]!, v.chapters[15]!].map((c, i) => ({ ...c, index: i + 1, counter: `${i + 1} of 5` })) });

async function open() {
  await userEvent.click(screen.getByText("open"));
  await screen.findByRole("dialog", { name: "Monthly recap" });
}

afterEach(() => {
  delete document.documentElement.dataset.motion;
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("when the API rejects", () => {
  it("announces that the Rewind could not load and keeps a Close button", async () => {
    const base = fixtureApi();
    const api: MothApi = { ...base, getRewindView: vi.fn(() => Promise.reject(new Error("Disk busy."))) };
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <Opener />
            <Rewind onSupport={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await userEvent.click(screen.getByText("open"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Monthly recap couldn't load. Disk busy.");
    expect(screen.getByRole("button", { name: "Close recap" })).toBeInTheDocument();
  });
});

describe("copy", () => {
  it("renders the fixed words the view carries", async () => {
    setup((v) => ({ ...five(v), copy: { ...v.copy, close: "CLOSE-X" } }));
    await open();
    expect(screen.getByText("hours of play, Mira.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Scroll/ })).toBeNull();
    expect(screen.getByRole("button", { name: "CLOSE-X" })).toBeInTheDocument();
  });
});

const label = (text: string) => screen.getByText(text, { selector: ".rw-seg-label" });
const key = (k: string) => fireEvent.keyDown(window, { key: k });
const stage = () => document.querySelector<HTMLElement>(".rw-stage")!;
const slideIds = () => Array.from(document.querySelectorAll<HTMLElement>(".rw-slide")).map((el) => el.dataset.rw);

function sizeStage() {
  vi.spyOn(stage(), "getBoundingClientRect").mockReturnValue({ left: 0, top: 0, right: 1000, bottom: 600, width: 1000, height: 600, x: 0, y: 0, toJSON: () => ({}) });
}

describe("chrome", () => {
  it("has one segment for each chapter that plays and labels the current one", async () => {
    setup(five);
    await open();
    expect(screen.getAllByRole("button", { name: /^(This year|Top game|Top three|Month by month|Share)$/ })).toHaveLength(5);
    expect(document.querySelectorAll(".rw-seg")).toHaveLength(5);
    expect(label("This year · 01 / 05")).toBeInTheDocument();
  });

  it("the total shrinks when chapters skip", async () => {
    setup((v) => ({ ...five(v), chapters: five(v).chapters.slice(0, 3).map((c, i) => ({ ...c, index: i + 1 })) }));
    await open();
    expect(document.querySelectorAll(".rw-seg")).toHaveLength(3);
    expect(label("This year · 01 / 03")).toBeInTheDocument();
  });

  it("mounts only the current slide", async () => {
    setup(five);
    await open();
    expect(slideIds()).toEqual(["1"]);
    key("ArrowRight");
    await screen.findByText("Top game · 02 / 05", { selector: ".rw-seg-label" });
    expect(slideIds()).toEqual(["2"]);
  });

  it("moves with the arrow keys, pauses on Space and closes with Escape", async () => {
    setup(five);
    await open();
    key("ArrowRight");
    await screen.findByText("Top game · 02 / 05");
    key("ArrowDown");
    await screen.findByText("Top three · 03 / 05");
    key("ArrowLeft");
    await screen.findByText("Top game · 02 / 05");
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
    key(" ");
    expect(await screen.findByRole("button", { name: "Play recap" })).toBeInTheDocument();
    key(" ");
    expect(await screen.findByRole("button", { name: "Pause" })).toBeInTheDocument();
    key("Escape");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Monthly recap" })).toBeNull());
    expect(screen.getByTestId("scope")).toHaveTextContent("closed");
  });

  it("the right half goes on and the left half goes back", async () => {
    setup(five);
    await open();
    sizeStage();
    fireEvent.click(stage(), { clientX: 800 });
    await screen.findByText("Top game · 02 / 05");
    fireEvent.click(stage(), { clientX: 100 });
    await screen.findByText("This year · 01 / 05");
  });

  it("the buttons step, disable at the ends and close", async () => {
    setup(five);
    await open();
    const prev = screen.getByRole("button", { name: "Previous section" });
    const next = screen.getByRole("button", { name: "Next section" });
    expect(prev).toBeDisabled();
    await userEvent.click(next);
    await screen.findByText("Top game · 02 / 05");
    expect(prev).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Month by month" }));
    await screen.findByText("Month by month · 04 / 05");
    await userEvent.click(screen.getByRole("button", { name: "Share" }));
    await screen.findByText("Share · 05 / 05");
    expect(next).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Close recap" }));
    expect(screen.getByTestId("scope")).toHaveTextContent("closed");
  });

  it("holding a press pauses until it is released and does not turn the page", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    setup(five);
    await open();
    sizeStage();
    fireEvent.pointerDown(stage());
    await act(() => vi.advanceTimersByTimeAsync(300));
    expect(screen.getByRole("button", { name: "Play recap" })).toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(12000));
    expect(label("This year · 01 / 05")).toBeInTheDocument();
    fireEvent.pointerUp(stage());
    fireEvent.click(stage(), { clientX: 800 });
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
    expect(label("This year · 01 / 05")).toBeInTheDocument();
  });

  it("a quick press is a tap, not a hold", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    setup(five);
    await open();
    sizeStage();
    fireEvent.pointerDown(stage());
    await act(() => vi.advanceTimersByTimeAsync(100));
    fireEvent.pointerUp(stage());
    fireEvent.click(stage(), { clientX: 800 });
    await act(() => vi.advanceTimersByTimeAsync(400));
    expect(label("Top game · 02 / 05")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
  });

  it("autoplays every 9 seconds, fills the segment, and stops when paused", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    setup(five);
    await open();
    await act(() => vi.advanceTimersByTimeAsync(4500));
    const fraction = Number(/scaleX\((.*)\)/.exec(document.querySelector<HTMLElement>(".rw-seg-fill")!.style.transform)![1]);
    expect(fraction).toBeGreaterThan(0.45);
    expect(fraction).toBeLessThan(0.55);
    await act(() => vi.advanceTimersByTimeAsync(4500));
    expect(label("Top game · 02 / 05")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    await act(() => vi.advanceTimersByTimeAsync(20000));
    expect(label("Top game · 02 / 05")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Play recap" }));
    await act(() => vi.advanceTimersByTimeAsync(9000));
    expect(label("Top three · 03 / 05")).toBeInTheDocument();
  });

  it("clicking a segment restarts the autoplay clock", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    setup(five);
    await open();
    await act(() => vi.advanceTimersByTimeAsync(8000));
    fireEvent.click(screen.getByRole("button", { name: "Month by month" }));
    await act(() => vi.advanceTimersByTimeAsync(2000));
    expect(label("Month by month · 04 / 05")).toBeInTheDocument();
  });

  it("stops on Share and on the End card, and Play again starts over", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    setup();
    await open();
    for (let n = 0; n < 14; n++) key("ArrowRight");
    expect(label("What's coming up · 15 / 17")).toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(9000));
    expect(label("Share · 16 / 17")).toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(60000));
    expect(label("Share · 16 / 17")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Play recap" })).toBeInTheDocument();
    key("ArrowRight");
    expect(label("The end · 17 / 17")).toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(60000));
    expect(label("The end · 17 / 17")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Play again" }));
    expect(label("This year · 01 / 17")).toBeInTheDocument();
    expect(slideIds()).toEqual(["1"]);
    await act(() => vi.advanceTimersByTimeAsync(9000));
    expect(label("Top game · 02 / 17")).toBeInTheDocument();
  });

  it("Play on the Share chapter goes on to the End card", async () => {
    setup();
    await open();
    for (let n = 0; n < 15; n++) key("ArrowRight");
    expect(label("Share · 16 / 17")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Play recap" }));
    expect(label("The end · 17 / 17")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Play recap" }));
    expect(label("This year · 01 / 17")).toBeInTheDocument();
  });
});

describe("every chapter", () => {
  it("renders all seventeen of the full year, one after another", async () => {
    setup();
    await open();
    for (let n = 2; n <= 17; n++) {
      key("ArrowRight");
      await screen.findByText(new RegExp(`· ${String(n).padStart(2, "0")} / 17$`), { selector: ".rw-seg-label" });
      expect(slideIds()).toEqual([String(n)]);
    }
    expect(screen.getByText("End of recap.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Back to Moth" })).toBeInTheDocument();
    expect(document.querySelectorAll(".rw-burst")).toHaveLength(0);
  });
});

describe("reveal", () => {
  it("plays the entrances by default and re-keys them for each slide", async () => {
    setup(five);
    await open();
    const first = document.querySelector(".rv-rise");
    expect(first).not.toBeNull();
    key("ArrowRight");
    await screen.findByText("Top game · 02 / 05");
    expect(document.querySelector(".rv-rise")).not.toBe(first);
  });
});

describe("reduced motion", () => {
  it("mounts no marquee, shows the final hours and leaves every entrance in its final state", async () => {
    document.documentElement.dataset.motion = "reduce";
    setup(five);
    await open();
    await screen.findByText("559");
    expect(document.querySelector(".fx-marquee")).toBeNull();
    expect(document.querySelectorAll(".rv[data-still]").length).toBeGreaterThan(0);
    expect(document.querySelector(".rv-rise")).toBeNull();
    key("ArrowRight");
    await screen.findByText("Top game · 02 / 05");
    expect(document.querySelector("canvas")).toBeNull();
  });
});

describe("reduced motion autoplay", () => {
  it("starts paused", async () => {
    document.documentElement.dataset.motion = "reduce";
    setup(five);
    await open();
    expect(await screen.findByRole("button", { name: "Play recap" })).toBeInTheDocument();
  });
});

describe("share builder", () => {
  async function toShare() {
    await open();
    await userEvent.click(screen.getByRole("button", { name: "Share" }));
    await screen.findByRole("button", { name: "Save image" });
  }

  it("has no Copy link and the options change the preview", async () => {
    setup();
    await open();
    await userEvent.click(screen.getByRole("button", { name: "Share" }));
    await screen.findByRole("button", { name: "Save image" });
    expect(screen.queryByRole("button", { name: /copy link/i })).toBeNull();
    const card = () => document.querySelector(".rw-card");
    await userEvent.click(screen.getByRole("button", { name: "Ember" }));
    expect(card()).toHaveAttribute("data-look", "ember");
    await userEvent.click(screen.getByRole("button", { name: /^Wide/ }));
    expect(card()).toHaveAttribute("data-shape", "wide");
    await userEvent.click(within(document.querySelector(".rw-share-opts") as HTMLElement).getByRole("button", { name: "Top game" }));
    expect(card()).toHaveAccessibleName(expect.stringContaining("my game of the year"));
    expect(screen.queryByRole("switch", { name: /covers/i })).toBeNull();
    expect(card()).toHaveAccessibleName(expect.stringContaining("Mira"));
    await userEvent.click(screen.getByRole("switch", { name: "Show my name" }));
    expect(card()).not.toHaveAccessibleName(expect.stringContaining("Mira"));
    expect(card()).not.toHaveAccessibleName(expect.stringContaining("mira.plays"));
  });

  it("Save image sends a PNG blob to the backend", async () => {
    const png = new Blob([new Uint8Array([137, 80, 78, 71])], { type: "image/png" });
    const fake = new Proxy({}, { get: (_t, k) => (k === "measureText" ? (s: string) => ({ width: s.length * 8 }) : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : () => {}), set: () => true });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fake as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation((cb) => cb(png));
    vi.stubGlobal("Path2D", class {});
    vi.stubGlobal(
      "Image",
      class {
        onerror: (() => void) | null = null;
        set src(_v: string) {
          queueMicrotask(() => this.onerror?.());
        }
      },
    );
    const { api } = setup();
    await toShare();
    await userEvent.click(screen.getByRole("button", { name: "Save image" }));
    await waitFor(() => expect(api.saveShareImage).toHaveBeenCalled());
    const [blob, name] = vi.mocked(api.saveShareImage).mock.calls[0]!;
    expect(blob.type).toBe("image/png");
    expect(name).toBe("moth-rewind-2026");
    await userEvent.click(screen.getByRole("button", { name: "Copy image" }));
    await waitFor(() => expect(api.copyShareImage).toHaveBeenCalled());
  });

  it("the support nudge opens the Support handler", async () => {
    const { onSupport } = setup();
    await toShare();
    await userEvent.click(screen.getByRole("button", { name: /Support Moth/ }));
    expect(onSupport).toHaveBeenCalled();
  });
});

beforeEach(() => {
  setCoverUrls({});
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});

describe("scrolling body", () => {
  it("is a named, focusable region off the TV", async () => {
    setup(five);
    await open();
    const body = document.querySelector<HTMLElement>(".rw-slide > .rwa");
    expect(body).not.toBeNull();
    expect(body).toHaveAttribute("tabindex", "0");
    expect(body).toHaveAttribute("role", "region");
    expect(body?.getAttribute("aria-label")).toMatch(/, scrolls$/);
  });
});

describe("a failed load", () => {
  it("loads again from Try again", async () => {
    const base = fixtureApi();
    const getRewindView = vi.fn(base.getRewindView).mockImplementationOnce(() => Promise.reject(new Error("Disk busy.")));
    render(
      <ApiContext.Provider value={{ ...base, getRewindView }}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <Opener />
            <Rewind onSupport={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await userEvent.click(screen.getByText("open"));
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(getRewindView).toHaveBeenCalledTimes(2);
  });
});
