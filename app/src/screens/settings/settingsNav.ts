import { expect } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Settings shows one group at a time: tests open the group they need from the sidebar. */
export async function openGroup(name: string) {
  const nav = await screen.findByRole("navigation", { name: "Settings groups" });
  await userEvent.setup().click(within(nav).getByRole("button", { name: new RegExp(`^${escape(name)}`) }));
  await within(nav).findByRole("button", { name: new RegExp(`^${escape(name)}`), current: "page" });
}

/** Opens the detail page behind a row by its label (groups first, then the row). */
export async function openDetail(label: string) {
  const row = await screen.findByRole("button", { name: new RegExp(`^${escape(label)}`) });
  await userEvent.setup().click(row);
  await waitFor(() => expect(document.querySelector(".st-detail")).not.toBeNull());
}
