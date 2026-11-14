import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { LicenceInfo } from "../../bindings/LicenceInfo";
import { OverlayContext, type Overlays } from "../../shell/overlayContext";
import { ThemeKey } from "./ThemeKey";

const MEMBER: LicenceInfo = { kind: "member", holder: "Mira Kovač", until: "2027-03-12", themes: ["sweetheart", "christmas"] };
const PACK: LicenceInfo = { kind: "pack", holder: "Mira Kovač", until: null, themes: ["christmas"] };

function mount(api: Partial<ReturnType<typeof fixtureApi>>, support = false) {
  const onChanged = vi.fn();
  const openSupport = vi.fn();
  const overlays = { openSupport } as unknown as Overlays;
  render(
    <ApiContext.Provider value={{ ...fixtureApi(), ...api }}>
      <OverlayContext.Provider value={overlays}>
        <ThemeKey support={support} onChanged={onChanged} />
      </OverlayContext.Provider>
    </ApiContext.Provider>,
  );
  return { onChanged, openSupport, user: userEvent.setup() };
}

describe("ThemeKey", () => {
  it("adds a pasted key, says so, clears the box, lists the keys and reloads Settings", async () => {
    let held: LicenceInfo[] = [];
    const importLicence = vi.fn(() => {
      held = [MEMBER, PACK];
      return Promise.resolve("Key added. Your themes are unlocked.");
    });
    const { user, onChanged } = mount({ importLicence, listLicences: () => Promise.resolve(held) });
    const box = screen.getByRole("textbox", { name: "Theme key" });
    expect(screen.getByRole("button", { name: "Add key" })).toBeDisabled();
    await user.click(box);
    await user.paste("  MOTH-LICENCE-1.a.b  ");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    expect(importLicence).toHaveBeenCalledWith("MOTH-LICENCE-1.a.b");
    expect(await screen.findByRole("status")).toHaveTextContent("Key added. Your themes are unlocked.");
    expect(box).toHaveValue("");
    expect(onChanged).toHaveBeenCalled();
    const rows = await screen.findAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("Member · Mira Kovač");
    expect(rows[0]).toHaveTextContent("Valid until 12 Mar 2027");
    expect(rows[1]).toHaveTextContent("Yours for good");
  });

  it("a wrong key keeps the text, marks the box and says why until the text changes", async () => {
    const { user, onChanged } = mount({ importLicence: () => Promise.reject(new Error("That key is not a Moth key. Paste the whole text from the email.")), listLicences: () => Promise.resolve([]) });
    const box = screen.getByRole("textbox", { name: "Theme key" });
    await user.click(box);
    await user.paste("MOTH-LICENSE-1.x");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("That key is not a Moth key.");
    expect(box).toHaveAttribute("aria-invalid", "true");
    expect(box).toHaveValue("MOTH-LICENSE-1.x");
    expect(onChanged).not.toHaveBeenCalled();
    await user.type(box, "y");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("offers the supporter page only where there is one", async () => {
    const { user, openSupport } = mount({ listLicences: () => Promise.resolve([]) }, true);
    await user.click(screen.getByRole("button", { name: "Open the supporter page" }));
    expect(openSupport).toHaveBeenCalled();
  });

  it("has no supporter row without a link, and no key list before a key", async () => {
    mount({ listLicences: () => Promise.resolve([]) });
    expect(screen.queryByText("Support Moth")).toBeNull();
    expect(screen.queryByRole("list")).toBeNull();
  });
});
