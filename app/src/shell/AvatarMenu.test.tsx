import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AvatarMenu } from "./AvatarMenu";
import { ProfileMenuContext } from "./profile";
import { ShellProvider } from "./ShellProvider";
import { describe, expect, it } from "vitest";
import { fixtureApi } from "../api/fixture";
import { renderApp } from "../testApp";

const url = "art://localhost/avatar?v=9";

describe("avatar menu avatar", () => {
  it("shows the profile picture on the avatar button when there is one", async () => {
    const base = fixtureApi();
    renderApp("tonight", { getSettingsView: () => base.getSettingsView().then((v) => ({ ...v, profile: { ...v.profile, avatar_url: url } })) });
    const button = await screen.findByRole("button", { name: "Your profile" });
    await waitFor(() => expect(button.querySelector("img")).not.toBeNull());
    expect(button.querySelector("img")?.getAttribute("src")).toBe(url);
    expect(button.querySelector("img")?.getAttribute("alt")).toBe("");
  });

  it("shows the initial without one", async () => {
    renderApp("tonight");
    const button = await screen.findByRole("button", { name: "Your profile" });
    await waitFor(() => expect(button.textContent).toBe("M"));
    expect(button.querySelector("img")).toBeNull();
  });
});

describe("avatar menu entries", () => {
  const menu = { aria_label: "Profile", who: "Me", sub: "", items: [
    { id: "search", label: "Search", icon: "magnifying-glass", mobile_only: true },
    { id: "year", label: "Year", icon: "calendar", mobile_only: false },
  ] };
  const open = async (props: { mobile: boolean; headerHasSearch?: boolean }) => {
    render(
      <ProfileMenuContext.Provider value={menu}>
        <ShellProvider initialScreen="tonight">
          <AvatarMenu {...props} onSupport={() => undefined} onPublicPage={() => undefined} />
        </ShellProvider>
      </ProfileMenuContext.Provider>,
    );
    await userEvent.setup().click(screen.getByRole("button", { name: "Your profile" }));
  };

  it("lists Search on a narrow desktop header that dropped its search button", async () => {
    await open({ mobile: false, headerHasSearch: false });
    expect(screen.getByRole("menuitem", { name: "Search" })).toBeInTheDocument();
  });

  it("keeps Search out of the menu when the header shows it", async () => {
    await open({ mobile: false });
    expect(screen.queryByRole("menuitem", { name: "Search" })).toBeNull();
  });
});
