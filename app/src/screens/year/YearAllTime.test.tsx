import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { Year } from "./Year";

async function openAll(tab: string) {
  const user = userEvent.setup();
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellProvider initialScreen="year" captureKeys={false}>
          <Year />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  await user.click(await screen.findByLabelText("All time"));
  await screen.findByText("All-time card");
  await user.click(screen.getByRole("button", { name: tab }));
  return user;
}

afterEach(() => window.history.replaceState({}, "", "/"));

describe("Year, all time", () => {
  it("Overview: the strip is month by month, grouped by year, and says so", async () => {
    await openAll("Overview");
    expect(await screen.findByRole("heading", { name: "Month by month" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^2025,/ })).toBeInTheDocument();
    expect(screen.queryByText("Year by year")).toBeNull();
    expect(screen.getAllByText("Month by month")).toHaveLength(1);
    expect(screen.getByRole("list", { name: "Months" })).toBeInTheDocument();
    expect(screen.getByText("Hours by game")).toBeInTheDocument();
  });

  it("Time: names the hours from before Moth and starts the running total at them", async () => {
    await openAll("Time");
    const note = await screen.findByText(/have no date. Charts show only dated days/);
    expect(within(note.closest(".yr-before") as HTMLElement).getByText("Before Moth")).toBeInTheDocument();
    expect(within(note.closest(".yr-before") as HTMLElement).getByText("270h")).toBeInTheDocument();
    const running = screen.getByRole("region", { name: "Running total" });
    expect(within(running).getByText(/^In all/)).toBeInTheDocument();
    expect(within(running).queryByText(/^This year/)).toBeNull();
    expect(running).toHaveTextContent("270h of it from before Moth");
  });

  it("Platforms: store cards say how much of their hours came from before Moth, and devices (under Time) keep an Unknown device row", async () => {
    await openAll("Stores");
    const stores = await screen.findByRole("region", { name: "Stores" });
    expect(within(stores).getAllByText(/h before Moth$/).length).toBeGreaterThan(0);
    await userEvent.setup().click(screen.getByRole("button", { name: "Time" }));
    const devices = await screen.findByRole("region", { name: "Devices" });
    expect(within(devices).getByText("Unknown device")).toBeInTheDocument();
    expect(within(devices).getByText("from before Moth")).toBeInTheDocument();
  });

  it("Collection: the legend talks about all time", async () => {
    await openAll("Collection");
    expect(await screen.findByText("Hours played, with those from before Moth")).toBeInTheDocument();
  });
});

describe("Year, all time, Overview", () => {
  it("draws a strip of years and opens a chapter by year", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api: MothApi = { ...base, getYearView: vi.fn(base.getYearView.bind(base)) };
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByLabelText("All time"));
    await screen.findByText("All-time card");
    await waitFor(() => expect(document.querySelector(".yr-chapter-kicker, .yr-ov-story")).not.toBeNull());
    const y2025 = screen.getByRole("button", { name: /^2025,/ });
    expect(screen.getByRole("button", { name: /^2026,/ })).toBeInTheDocument();
    await user.click(y2025);
    await waitFor(() => expect(api.getYearView).toHaveBeenLastCalledWith(expect.objectContaining({ window: "all", chapter: 0, chapter_year: 2025 })));
  });

  it("drops the chapter when the window changes", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api: MothApi = { ...base, getYearView: vi.fn(base.getYearView.bind(base)) };
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByLabelText("All time"));
    await user.click(await screen.findByRole("button", { name: /^2025,/ }));
    await user.click(screen.getByLabelText("This year"));
    await waitFor(() => expect(api.getYearView).toHaveBeenLastCalledWith(expect.objectContaining({ window: "year", chapter: null, chapter_year: null })));
  });
});

describe("Year, this year", () => {
  it("has no Before Moth banner and keeps the This year legend", async () => {
    window.history.replaceState({}, "", "/");
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByLabelText("This year"));
    await user.click(await screen.findByRole("button", { name: "Time" }));
    expect(await screen.findByText(/^This year/, { selector: ".yr-legend span" })).toBeInTheDocument();
    expect(document.querySelector(".yr-before")).toBeNull();
  });
});
