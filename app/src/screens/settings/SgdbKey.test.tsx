import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { SgdbKey } from "./SgdbKey";
import { ApiContext } from "../../api";
import { ToastProvider } from "../../components/Toast";
import { testApi } from "../../testApp";
import type { MothApi } from "../../api/MothApi";

function renderWithApi(ui: React.ReactElement, over: Partial<MothApi>) {
  return render(
    <ApiContext.Provider value={testApi(over)}>
      <ToastProvider>{ui}</ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("SgdbKey", () => {
  it("saves a typed key and then shows it as saved", async () => {
    let saved = false;
    const api = { getSgdbKeySaved: vi.fn(() => Promise.resolve(saved)), setSgdbKey: vi.fn(() => ((saved = true), Promise.resolve(true))), clearSgdbKey: vi.fn() };
    renderWithApi(<SgdbKey />, api);
    await userEvent.type(await screen.findByLabelText("SteamGridDB API key"), " abc ");
    await userEvent.click(screen.getByRole("button", { name: "Save key for SteamGridDB" }));
    await waitFor(() => expect(document.querySelector("[data-row=sgdb-saved]")).not.toBeNull());
    expect(api.setSgdbKey).toHaveBeenCalledWith("abc");
  });

  it("removes a saved key and brings the key input back", async () => {
    let saved = true;
    const api = { getSgdbKeySaved: vi.fn(() => Promise.resolve(saved)), clearSgdbKey: vi.fn(() => ((saved = false), Promise.resolve(false))) };
    renderWithApi(<SgdbKey />, api);
    await userEvent.click(await screen.findByRole("button", { name: "Remove key" }));
    expect(api.clearSgdbKey).not.toHaveBeenCalled();
    await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove key" }));
    expect(await screen.findByLabelText("SteamGridDB API key")).not.toBeNull();
    expect(api.clearSgdbKey).toHaveBeenCalledTimes(1);
  });

  it("keeps a refused key's reason under the field until it is edited", async () => {
    renderWithApi(<SgdbKey />, { getSgdbKeySaved: () => Promise.resolve(false), setSgdbKey: () => Promise.reject(new Error("That key was refused.")) });
    const input = await screen.findByLabelText("SteamGridDB API key");
    await userEvent.type(input, "abc");
    await userEvent.click(screen.getByRole("button", { name: "Save key for SteamGridDB" }));
    await waitFor(() => expect(input.getAttribute("aria-invalid")).toBe("true"));
    expect(screen.getAllByRole("alert").some((a) => a.textContent === "That key was refused.")).toBe(true);
    await userEvent.type(input, "d");
    expect(input.getAttribute("aria-invalid")).toBeNull();
  });

  it("says so when the keychain cannot be read instead of offering a blank field as if nothing were saved", async () => {
    renderWithApi(<SgdbKey />, { getSgdbKeySaved: () => Promise.reject(new Error("The keychain is locked.")) });
    expect((await screen.findByRole("alert")).textContent).toContain("keychain is locked");
    expect(screen.queryByLabelText("SteamGridDB API key")).toBeNull();
    expect(screen.queryByRole("button", { name: "Save key for SteamGridDB" })).toBeNull();
  });
});
