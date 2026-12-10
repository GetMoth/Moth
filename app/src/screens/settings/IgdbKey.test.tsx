import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { IgdbKey } from "./IgdbKey";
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

describe("IgdbKey", () => {
  it("saves a typed Client ID and Secret and then shows them as saved", async () => {
    let saved = false;
    const api = { getIgdbKeySaved: vi.fn(() => Promise.resolve(saved)), setIgdbKey: vi.fn(() => ((saved = true), Promise.resolve(true))), clearIgdbKey: vi.fn() };
    renderWithApi(<IgdbKey />, api);
    const save = await screen.findByRole("button", { name: "Save key for IGDB" });
    await userEvent.type(screen.getByLabelText("Twitch Client ID"), " cid ");
    expect((save as HTMLButtonElement).disabled).toBe(true);
    await userEvent.type(screen.getByLabelText("Twitch Client Secret"), "secret");
    await userEvent.click(save);
    await waitFor(() => expect(document.querySelector("[data-row=igdb-saved]")).not.toBeNull());
    expect(api.setIgdbKey).toHaveBeenCalledWith("cid", "secret");
  });

  it("removes a saved key and brings the fields back", async () => {
    let saved = true;
    const api = { getIgdbKeySaved: vi.fn(() => Promise.resolve(saved)), clearIgdbKey: vi.fn(() => ((saved = false), Promise.resolve(false))) };
    renderWithApi(<IgdbKey />, api);
    await userEvent.click(await screen.findByRole("button", { name: "Remove key" }));
    expect(api.clearIgdbKey).not.toHaveBeenCalled();
    await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove key" }));
    expect(await screen.findByLabelText("Twitch Client ID")).not.toBeNull();
    expect(api.clearIgdbKey).toHaveBeenCalledTimes(1);
  });

  it("keeps a refused key's reason under the field until it is edited", async () => {
    renderWithApi(<IgdbKey />, { getIgdbKeySaved: () => Promise.resolve(false), setIgdbKey: () => Promise.reject(new Error("That key was refused.")) });
    const input = await screen.findByLabelText("Twitch Client ID");
    await userEvent.type(input, "abc");
    await userEvent.type(screen.getByLabelText("Twitch Client Secret"), "secret");
    await userEvent.click(screen.getByRole("button", { name: "Save key for IGDB" }));
    await waitFor(() => expect(input.getAttribute("aria-invalid")).toBe("true"));
    expect(screen.getAllByRole("alert").some((a) => a.textContent === "That key was refused.")).toBe(true);
    await userEvent.type(input, "d");
    expect(input.getAttribute("aria-invalid")).toBeNull();
  });

  it("says so when the keychain cannot be read", async () => {
    renderWithApi(<IgdbKey />, { getIgdbKeySaved: () => Promise.reject(new Error("The keychain is locked.")) });
    expect((await screen.findByRole("alert")).textContent).toContain("keychain is locked");
    expect(screen.queryByLabelText("Twitch Client ID")).toBeNull();
  });
});
