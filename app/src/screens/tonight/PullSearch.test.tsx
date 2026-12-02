import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { ApiContext } from "../../api";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { PullSearch } from "./PullSearch";

describe("PullSearch keyboard", () => {
  it("opens into the field and Escape returns focus to the trigger", async () => {
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="tonight" captureKeys={false}>
        <PullSearch />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    await user.click(screen.getByRole("button", { name: "Search your library" }));
    expect(screen.getByRole("searchbox", { name: "Search your library" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Search your library" })).toHaveFocus();
  });
});
