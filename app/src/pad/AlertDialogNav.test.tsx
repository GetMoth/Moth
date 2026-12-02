import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { DeleteDialog } from "../screens/settings/KeepsSection";
import { mountPad } from "./padHarness";
import type { KeepsSection } from "../bindings/KeepsSection";

const original = HTMLElement.prototype.getBoundingClientRect;
afterEach(() => void (HTMLElement.prototype.getBoundingClientRect = original));

/** jsdom has no layout: stack controls in DOM order, but put the outside button right under the confirm field, closer than Cancel. */
function stackLayout() {
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    const all = Array.from(document.querySelectorAll("button, input, [tabindex]"));
    const field = all.findIndex((el) => el.id === "del-confirm");
    const y = this.textContent === "Outside" ? field * 100 + 40 : Math.max(0, all.indexOf(this)) * 100;
    return { x: 10, y, left: 10, top: y, width: 200, height: 64, right: 210, bottom: y + 64, toJSON: () => ({}) } as DOMRect;
  };
}

describe("the pad inside an alert dialog", () => {
  it("Down from the confirm field stays in the Delete-all dialog", async () => {
    const view = { dialog: { title: "Delete everything?", body: "This cannot be undone.", backup_link: "Back up first", confirm_label: "Type DELETE", confirm_word: "DELETE", cancel: "Cancel", go: "Delete", ok: "" } } as unknown as KeepsSection;
    const m = mountPad(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <button type="button">Outside</button>
          <DeleteDialog view={view} onClose={() => {}} />
        </ToastProvider>
      </ApiContext.Provider>,
    );
    stackLayout();
    const dialog = await screen.findByRole("alertdialog");
    const field = screen.getByLabelText("Type DELETE");
    field.focus();
    m.press("down");
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    expect(document.activeElement).not.toBe(field);
    expect(["Cancel", "Delete"]).toContain((document.activeElement as HTMLElement).textContent);
  });
});
