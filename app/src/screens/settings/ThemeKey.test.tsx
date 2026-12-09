import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { FileDrag } from "../../bindings/FileDrag";
import type { LicenceInfo } from "../../bindings/LicenceInfo";
import type { PackDownload } from "../../bindings/PackDownload";
import { OverlayContext, type Overlays } from "../../shell/overlayContext";
import { ThemeKey } from "./ThemeKey";

const MEMBER: LicenceInfo = { kind: "member", holder: "Mira Kovač", until: "2027-03-12", themes: ["all"], packs: ["sweetheart", "christmas"], pack_status: ["ready", "ready"] };
const PACK: LicenceInfo = { kind: "pack", holder: "Mira Kovač", until: null, themes: ["christmas"], packs: ["christmas"], pack_status: ["ready"] };

function mount(api: Partial<ReturnType<typeof fixtureApi>>, support = false) {
  const onChanged = vi.fn();
  const openSupport = vi.fn();
  const overlays = { openSupport } as unknown as Overlays;
  return { onChanged, openSupport, user: userEvent.setup(), ...render(
    <ApiContext.Provider value={{ ...fixtureApi(), ...api }}>
      <OverlayContext.Provider value={overlays}>
        <ThemeKey support={support} onChanged={onChanged} />
      </OverlayContext.Provider>
    </ApiContext.Provider>,
  ) };
}

/** An `onFileDrag` that hands the test the callback, with the drop area placed at 100,100 to 300,200 in page pixels. */
function drags() {
  let send: (d: FileDrag) => void = () => {};
  const off = vi.fn();
  const onFileDrag = vi.fn((cb: (d: FileDrag) => void) => {
    send = cb;
    return off;
  });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const on = this.classList.contains("st-key-drop");
    return { left: on ? 100 : 0, top: on ? 100 : 0, right: on ? 300 : 0, bottom: on ? 200 : 0, width: on ? 200 : 0, height: on ? 100 : 0, x: 0, y: 0, toJSON: () => ({}) } as DOMRect;
  });
  return { onFileDrag, off, drag: (d: FileDrag) => act(() => send(d)) };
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
    expect(await screen.findByText("Key added. Your themes are unlocked.")).toHaveAttribute("role", "status");
    expect(box).toHaveValue("");
    expect(onChanged).toHaveBeenCalled();
    const rows = await screen.findAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("Member · Mira Kovač");
    expect(rows[0]).toHaveTextContent("Valid until 12 Mar 2027");
    expect(rows[1]).toHaveTextContent("No expiry");
  });

  it("after a key is added it fetches the packs, says so while it runs, then says what happened", async () => {
    let finish: (d: PackDownload) => void = () => {};
    const downloadThemePacks = vi.fn(() => new Promise<PackDownload>((r) => (finish = r)));
    const { user } = mount({ importLicence: () => Promise.resolve("Key added. Your themes are unlocked."), listLicences: () => Promise.resolve([MEMBER]), downloadThemePacks });
    await user.click(screen.getByRole("textbox", { name: "Theme key" }));
    await user.paste("MOTH-LICENCE-1.a.b");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    expect(await screen.findByText("Downloading your themes…")).toBeInTheDocument();
    expect(downloadThemePacks).toHaveBeenCalledTimes(1);
    finish({ added: ["sweetheart"], failed: ["christmas"], message: "Couldn't download Christmas. Moth will try again later." });
    const line = await screen.findByText("Couldn't download Christmas. Moth will try again later.");
    expect(line).toHaveAttribute("data-tone", "bad");
    expect(screen.queryByText("Downloading your themes…")).toBeNull();
  });

  it("drops the download line when nothing needed fetching", async () => {
    const { user } = mount({ importLicence: () => Promise.resolve("Key added. Your themes are unlocked."), listLicences: () => Promise.resolve([PACK]) });
    await user.click(screen.getByRole("textbox", { name: "Theme key" }));
    await user.paste("MOTH-LICENCE-1.a.b");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    await screen.findByText("Key added. Your themes are unlocked.");
    await vi.waitFor(() => expect(screen.queryByText("Downloading your themes…")).toBeNull());
    expect(screen.getAllByRole("status")).toHaveLength(1);
  });

  it("a wrong key keeps the text, marks the box and says why under it until the text changes", async () => {
    const { user, onChanged } = mount({ importLicence: () => Promise.reject(new Error("Not a Moth key. Paste the whole text from the email.")), listLicences: () => Promise.resolve([]) });
    const box = screen.getByRole("textbox", { name: "Theme key" });
    await user.click(box);
    await user.paste("MOTH-LICENSE-1.x");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Not a Moth key.");
    expect(alert).toHaveClass("st-key-error");
    expect(alert.closest(".st-key-actions")).toBeNull();
    expect(box).toHaveAttribute("aria-invalid", "true");
    expect(box).toHaveValue("MOTH-LICENSE-1.x");
    expect(onChanged).not.toHaveBeenCalled();
    await user.type(box, "y");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it.each([
    "That's empty. Paste the key from the email.",
    "That's too long to be a key.",
    "That's where the file is, not the key. Use Load from file.",
    "This key is cut off. Copy the whole key from the email.",
    "That code doesn't look right. Codes look like MOTH-XXXX-XXXX-XXXX-XXXX.",
    "There's more than one key here. Add them one at a time.",
  ])("shows the backend's reason %j as the error line", async (why) => {
    const { user } = mount({ importLicence: () => Promise.reject(new Error(why)), listLicences: () => Promise.resolve([]) });
    await user.click(screen.getByRole("textbox", { name: "Theme key" }));
    await user.paste("/home/mira/moth.mothlicence");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(why);
    expect(alert).toHaveClass("st-key-error");
  });

  it("Load from file adds the key in the chosen file and keeps what is typed in the box", async () => {
    let held: LicenceInfo[] = [];
    const loadLicenceFile = vi.fn(() => {
      held = [PACK];
      return Promise.resolve("Key added. Your themes are unlocked.");
    });
    const importLicence = vi.fn();
    const { user, onChanged } = mount({ loadLicenceFile, importLicence, listLicences: () => Promise.resolve(held) });
    const box = screen.getByRole("textbox", { name: "Theme key" });
    await user.type(box, "half a key");
    const button = screen.getByRole("button", { name: "Load from file" });
    expect(button).toHaveClass("st-key-file");
    expect(button.querySelector("i")).toHaveClass("ph-file-arrow-up");
    expect(button.closest(".st-key-actions")).not.toBeNull();
    await user.click(button);
    expect(loadLicenceFile).toHaveBeenCalledTimes(1);
    expect(importLicence).not.toHaveBeenCalled();
    expect(await screen.findByText("Key added. Your themes are unlocked.")).toHaveAttribute("role", "status");
    expect(box).toHaveValue("half a key");
    expect(onChanged).toHaveBeenCalled();
    expect(await screen.findAllByRole("listitem")).toHaveLength(1);
  });

  it("a closed file dialog says nothing, and a refused file says why without marking the box", async () => {
    const loadLicenceFile = vi.fn().mockResolvedValueOnce(null).mockRejectedValueOnce(new Error("That's too long to be a key."));
    const { user, onChanged } = mount({ loadLicenceFile, listLicences: () => Promise.resolve([]) });
    const button = screen.getByRole("button", { name: "Load from file" });
    await user.click(button);
    await vi.waitFor(() => expect(button).toBeEnabled());
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    await user.click(button);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("That's too long to be a key.");
    expect(alert).toHaveClass("st-key-error");
    expect(screen.getByRole("textbox", { name: "Theme key" })).not.toHaveAttribute("aria-invalid");
    expect(onChanged).not.toHaveBeenCalled();
  });

  it("lights the field while a file is dragged over it and adds the key in a file dropped on it", async () => {
    const { onFileDrag, off, drag } = drags();
    const importDroppedLicence = vi.fn(() => Promise.resolve("Key added. Your themes are unlocked."));
    const { onChanged, unmount } = mount({ onFileDrag, importDroppedLicence, listLicences: () => Promise.resolve([MEMBER]) });
    const area = screen.getByRole("textbox", { name: "Theme key" }).closest(".st-key-drop");
    expect(area).not.toBeNull();
    expect(area).not.toHaveAttribute("data-over");
    drag({ kind: "over", x: 150, y: 150 });
    expect(area).toHaveAttribute("data-over", "true");
    drag({ kind: "over", x: 20, y: 150 });
    expect(area).not.toHaveAttribute("data-over");
    drag({ kind: "over", x: 299, y: 199 });
    expect(area).toHaveAttribute("data-over", "true");
    drag({ kind: "leave", x: 0, y: 0 });
    expect(area).not.toHaveAttribute("data-over");
    drag({ kind: "drop", x: 200, y: 120 });
    expect(area).not.toHaveAttribute("data-over");
    expect(importDroppedLicence).toHaveBeenCalledTimes(1);
    expect(await screen.findByText("Key added. Your themes are unlocked.")).toHaveAttribute("role", "status");
    expect(onChanged).toHaveBeenCalled();
    unmount();
    expect(off).toHaveBeenCalled();
  });

  it("ignores a file dropped anywhere but the field, and says why a dropped file is refused", async () => {
    const { onFileDrag, drag } = drags();
    const importDroppedLicence = vi.fn(() => Promise.reject(new Error("Not a Moth key. Paste the whole text from the email.")));
    mount({ onFileDrag, importDroppedLicence, listLicences: () => Promise.resolve([]) });
    drag({ kind: "drop", x: 400, y: 120 });
    expect(importDroppedLicence).not.toHaveBeenCalled();
    drag({ kind: "drop", x: 120, y: 180 });
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveClass("st-key-error");
    expect(alert).toHaveTextContent("Not a Moth key.");
  });

  it("says why a pack download failed and downloads again on Try again", async () => {
    const downloadThemePacks = vi.fn<() => Promise<PackDownload>>().mockRejectedValueOnce(new Error("No connection.")).mockResolvedValue({ added: [], failed: [], message: "" } as unknown as PackDownload);
    const { user } = mount({ importLicence: () => Promise.resolve("Key added."), listLicences: () => Promise.resolve([]), downloadThemePacks });
    await user.click(screen.getByRole("textbox", { name: "Theme key" }));
    await user.paste("MOTH-LICENCE-1.a.b");
    await user.click(screen.getByRole("button", { name: "Add key" }));
    expect(await screen.findByText("No connection.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(downloadThemePacks).toHaveBeenCalledTimes(2);
    expect(screen.queryByText("No connection.")).toBeNull();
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
