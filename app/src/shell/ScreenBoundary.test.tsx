import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { unavailableApi } from "../api/unavailable";
import { PartBoundary, RootBoundary, ScreenBoundary } from "./ScreenBoundary";

afterEach(() => vi.restoreAllMocks());

function Broken(): never {
  throw new Error("Cannot read properties of undefined (reading 'hours')");
}

describe("ScreenBoundary", () => {
  it("shows a way out instead of a blank app, records the problem and offers a report", async () => {
    const recordProblem = vi.fn(() => Promise.resolve());
    const onReport = vi.fn();
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    render(
      <ScreenBoundary api={{ ...unavailableApi, recordProblem }} screen="year" onReport={onReport}>
        <Broken />
      </ScreenBoundary>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("This screen couldn't load.");
    expect(recordProblem).toHaveBeenCalledWith(expect.stringMatching(/^year failed to draw: Cannot read properties/), expect.any(String));
    await userEvent.setup().click(screen.getByRole("button", { name: "Send a report" }));
    expect(onReport).toHaveBeenCalledOnce();
  });
});

describe("PartBoundary", () => {
  it("drops only the broken part, keeps its siblings and records the problem", () => {
    const recordProblem = vi.fn(() => Promise.resolve());
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    render(
      <div>
        <PartBoundary api={{ ...unavailableApi, recordProblem }} part="header">
          <Broken />
        </PartBoundary>
        <p>The rest of the app</p>
      </div>,
    );
    expect(screen.getByText("The rest of the app")).toBeInTheDocument();
    expect(recordProblem).toHaveBeenCalledWith(expect.stringMatching(/^header failed to draw: Cannot read properties/), expect.any(String));
  });
});

describe("boundary reset", () => {
  it("does not reset a crash that came in the update that changed the screen or reset key", () => {
    const recordProblem = vi.fn(() => Promise.resolve());
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const api = { ...unavailableApi, recordProblem };
    const screenView = render(
      <ScreenBoundary api={api} screen="a" onReport={() => undefined}>
        <p>fine</p>
      </ScreenBoundary>,
    );
    screenView.rerender(
      <ScreenBoundary api={api} screen="b" onReport={() => undefined}>
        <Broken />
      </ScreenBoundary>,
    );
    expect(recordProblem).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("alert")).toBeInTheDocument();
    screenView.unmount();
    recordProblem.mockClear();
    const part = render(
      <PartBoundary api={api} part="p" resetKey={1}>
        <p>fine</p>
      </PartBoundary>,
    );
    part.rerender(
      <PartBoundary api={api} part="p" resetKey={2}>
        <Broken />
      </PartBoundary>,
    );
    expect(recordProblem).toHaveBeenCalledTimes(1);
  });
});

describe("RootBoundary", () => {
  it("replaces a crashed app with Try again and Reload, and records the problem", async () => {
    const recordProblem = vi.fn(() => Promise.resolve());
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    let broken = true;
    function Maybe() {
      if (broken) throw new Error("boom");
      return <p>Back</p>;
    }
    render(
      <RootBoundary api={{ ...unavailableApi, recordProblem }}>
        <Maybe />
      </RootBoundary>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Moth had a problem");
    expect(screen.getByRole("button", { name: "Reload" })).toBeInTheDocument();
    expect(recordProblem).toHaveBeenCalledWith(expect.stringMatching(/^the app failed to draw: boom/), expect.any(String));
    broken = false;
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    expect(screen.getByText("Back")).toBeInTheDocument();
  });
});
