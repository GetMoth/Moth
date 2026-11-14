import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastContext } from "../components/toast-context";
import { ShellProvider } from "../shell/ShellProvider";
import { RememberChoiceDialog } from "./RememberChoiceDialog";

describe("RememberChoiceDialog", () => {
  it("shows a failed answer as an alert in the dialog and stays open", async () => {
    const base = fixtureApi();
    const q = (await base.getChoiceQuestions()).items[0]!;
    const api: MothApi = { ...base, answerChoice: () => Promise.reject(new Error("Disk busy.")) };
    const toast = vi.fn();
    const onClose = vi.fn();
    render(
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={toast}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <RememberChoiceDialog id={q.id} option={q.options[0]!.id} onClose={onClose} />
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>,
    );
    await userEvent.click(await screen.findByRole("button", { name: "Only this time" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Disk busy.");
    expect(onClose).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
  });
});
