import { act, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { PageHeader } from "./PageHeader";

afterEach(() => vi.useRealTimers());

it("keeps the clock running while nothing reloads the page", () => {
  vi.useFakeTimers({ now: new Date(2026, 11, 23, 21, 14, 55) });
  render(<PageHeader header={{ title: "Wednesday", meta: "23 Dec", date: "2026-12-23", streak: null }} />);
  expect(screen.getByText("23 Dec · 21:14")).toBeInTheDocument();
  act(() => void vi.advanceTimersByTime(10_000));
  expect(screen.getByText("23 Dec · 21:15")).toBeInTheDocument();
});
