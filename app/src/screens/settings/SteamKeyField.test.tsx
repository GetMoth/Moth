import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import type { KeyField } from "../../bindings/KeyField";
import { ToastProvider } from "../../components/Toast";
import { testApi } from "../../testApp";
import { SteamKeyField } from "./SteamKeyField";

const field: KeyField = {
  label: "Steam Web API key",
  tag: "Optional",
  placeholder: "Key",
  save_label: "Save key",
  hint: "Stays on this device",
  link_label: "Get a key",
  link_url: "https://steamcommunity.com/dev/apikey",
  profile_name: null,
  saved: false,
};

describe("the Steam key field", () => {
  it("opens its help link through the api, not as a page link", async () => {
    const openLink = vi.fn(() => Promise.resolve());
    render(
      <ApiContext.Provider value={testApi({ openLink })}>
        <ToastProvider>
          <SteamKeyField field={field} onSaved={vi.fn()} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(document.querySelector("a[target=_blank]")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Get a key" }));
    expect(openLink).toHaveBeenCalledWith("https://steamcommunity.com/dev/apikey");
  });

  it("keeps a refused key's reason next to the field until the input changes", async () => {
    render(
      <ApiContext.Provider value={testApi({ setSteamCredentials: () => Promise.reject(new Error("Steam refused this key.")) })}>
        <ToastProvider>
          <SteamKeyField field={field} onSaved={vi.fn()} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const input = screen.getByLabelText("Steam Web API key");
    await userEvent.type(input, "abc123");
    await userEvent.click(screen.getByRole("button", { name: "Save key" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Steam refused this key.");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(input).toHaveAccessibleDescription(/Stays on this device.*Steam refused this key\./);
    await userEvent.type(input, "4");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("tells the user when the link cannot be opened", async () => {
    const openLink = vi.fn(() => Promise.reject("no browser found"));
    render(
      <ApiContext.Provider value={testApi({ openLink })}>
        <ToastProvider>
          <SteamKeyField field={field} onSaved={vi.fn()} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await userEvent.click(screen.getByRole("button", { name: "Get a key" }));
    expect(await screen.findByText(/no browser found/)).toBeTruthy();
  });
});
