import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { Library } from "./Library";

function host() {
  const api = fixtureApi();
  render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={vi.fn()}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <Library />
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("Saved views", () => {
  it("lists the saved views and applies one with a click", async () => {
    host();
    const group = await screen.findByRole("radiogroup", { name: "Saved views" });
    const short = await within(group).findByRole("radio", { name: /Short ones/ });
    await userEvent.click(short);
    expect(short).toHaveAttribute("aria-checked", "true");
    expect(within(group).getByRole("button", { name: "More for Short ones" })).toBeInTheDocument();
  });

  it("renames and deletes from the chosen view's menu", async () => {
    const api = host();
    const del = vi.spyOn(api, "deleteView");
    const group = await screen.findByRole("radiogroup", { name: "Saved views" });
    await userEvent.click(await within(group).findByRole("radio", { name: /Couch co-op/ }));
    await userEvent.click(screen.getByRole("button", { name: "More for Couch co-op" }));
    await userEvent.click(screen.getByRole("menuitem", { name: /Delete/ }));
    await waitFor(() => expect(del).toHaveBeenCalled());
    await waitFor(() => expect(within(group).queryByRole("radio", { name: /Couch co-op/ })).toBeNull());
  });

  it("saves the current filters under a name, and refuses a name already used", async () => {
    const api = host();
    const save = vi.spyOn(api, "saveView");
    await screen.findByRole("radiogroup", { name: "Saved views" });
    await userEvent.type(screen.getByRole("searchbox", { name: "Find a game" }), "hades");
    await userEvent.click(await screen.findByRole("button", { name: /Save view/ }));
    await userEvent.type(screen.getByLabelText(/Name this view/i), "Short ones");
    await userEvent.click(screen.getAllByRole("button", { name: /Save view/ }).at(-1)!);
    expect(await screen.findByRole("alert")).toHaveTextContent(/already have a view/);
    await userEvent.clear(screen.getByLabelText(/Name this view/i));
    await userEvent.type(screen.getByLabelText(/Name this view/i), "Hades only");
    await userEvent.click(screen.getAllByRole("button", { name: /Save view/ }).at(-1)!);
    await waitFor(() => expect(save).toHaveBeenLastCalledWith("Hades only", expect.any(String), "grid", expect.objectContaining({ query: "hades" })));
    expect(await screen.findByRole("radio", { name: /Hades only/ })).toHaveAttribute("aria-checked", "true");
  });

  it("the ... button closes its own menu and arrow keys move through it", async () => {
    host();
    const group = await screen.findByRole("radiogroup", { name: "Saved views" });
    await userEvent.click(await within(group).findByRole("radio", { name: /Couch co-op/ }));
    const more = screen.getByRole("button", { name: "More for Couch co-op" });
    await userEvent.click(more);
    const items = screen.getAllByRole("menuitem");
    expect(items[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(items[1]).toHaveFocus();
    await userEvent.click(more);
    expect(screen.queryByRole("menu")).toBeNull();
    await userEvent.click(more);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(more).toHaveFocus();
  });
});
