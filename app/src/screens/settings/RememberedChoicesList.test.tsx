import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { RememberedChoicesList } from "./RememberedChoicesList";

const RULES = [
  {
    kind: "lost_play_copy",
    scope: "device:d1|game:7",
    text: "Which copy: acct|7 (for 7, on this computer)",
    hideOnly: false,
  },
  {
    kind: "lost_play_copy",
    scope: "device:d2|game:8",
    text: "Which copy: acct|8 (for 8, on Steam Deck)",
    hideOnly: true,
  },
  {
    kind: "lost_play_copy",
    scope: "device:d3|game:9",
    text: "Which copy: acct|9 (for 9, on a device that is no longer paired)",
    hideOnly: true,
  },
];

describe("RememberedChoicesList", () => {
  it("offers Ask me again on this computer's rule, Hide here on another device's, and names the device", async () => {
    const api = {
      ...fixtureApi(),
      getRememberedChoices: () =>
        Promise.resolve({ rules: RULES, decided: [] }),
    };
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider>
            <RememberedChoicesList />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(
      await screen.findByText("Which copy: acct|8 (for 8, on Steam Deck)"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Which copy: acct|7 (for 7, on this computer)"),
    ).toBeInTheDocument();
    expect(
      screen.getAllByRole("button", { name: "Ask me again" }),
    ).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: "Hide here" })).toHaveLength(
      2,
    );
  });
});
