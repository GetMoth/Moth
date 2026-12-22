import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { FileImportRow } from "./FileImportRow";

describe("FileImportRow (F5)", () => {
  it("shows file import under Optional and imports a chosen format", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const importFile = vi.fn(base.importFile.bind(base));
    const onChanged = vi.fn();
    render(
      <ApiContext.Provider value={{ ...base, importFile }}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight">
            <FileImportRow onChanged={onChanged} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const row = await screen.findByTestId("file-import-row");
    expect(row).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Choose" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "CSV" }));
    await waitFor(() => expect(importFile).toHaveBeenCalledWith("csv"));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
  });
});
