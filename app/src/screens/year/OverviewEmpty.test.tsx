import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import type { OverviewView } from "../../bindings/OverviewView";
import { OverviewTab } from "./OverviewTab";

describe("Overview with nothing played", () => {
  it("says so and offers Log missed play", () => {
    const overview = { months: [], chapter: null, glance: [], balance: null, lead: "", empty_note: "No play in this period yet.", add_missed: "Log missed play" } as unknown as OverviewView;
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <OverviewTab overview={overview} rewind={() => ({}) as never} onChapter={() => {}} onOpen={() => {}} onTab={() => {}} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(screen.getByText(/No play in this period yet/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Log missed play" })).toBeInTheDocument();
  });
});
