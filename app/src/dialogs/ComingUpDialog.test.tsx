import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useEffect } from "react";
import { describe, expect, it } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { useShell } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { Dialogs } from "./Dialogs";

function Opener() {
  const { openDialog } = useShell();
  useEffect(() => openDialog({ kind: "coming" }), [openDialog]);
  return null;
}

describe("ComingUpDialog", () => {
  it("lists the months and narrows them with the filter buttons", async () => {
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight">
            <Opener />
            <Dialogs />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await waitFor(() => expect(screen.getAllByRole("region").length).toBeGreaterThan(0));
    expect(screen.queryByText("Nothing wishlisted or announced yet.")).toBeNull();
    expect(screen.getByRole("button", { name: "DLC 0" })).toBeDisabled();
    const regions = screen.getAllByRole("region").length;
    fireEvent.click(screen.getByRole("button", { name: /^Wishlist/ }));
    expect(screen.getAllByRole("region")).toHaveLength(regions);
  });
});
