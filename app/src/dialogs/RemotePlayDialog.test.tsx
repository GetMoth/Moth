import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastContext } from "../components/toast-context";
import { MoreMenu } from "../screens/card/MoreMenu";
import type { CardMutations } from "../screens/card/useCardMutations";
import { ShellProvider } from "../shell/ShellProvider";
import { RemotePlayDialog } from "./RemotePlayDialog";

function wrap(api: MothApi, toast: (...args: unknown[]) => void, children: React.ReactNode) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={toast}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          {children}
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
}

describe("Remote Play", () => {
  it("asks which game a stream was and saves it only once answered", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const answerRemotePlay = vi.fn(api.answerRemotePlay);
    const toast = vi.fn();
    const onClose = vi.fn();
    wrap({ ...api, answerRemotePlay }, toast, <RemotePlayDialog id={1} onClose={onClose} />);
    expect(await screen.findByRole("dialog", { name: "What did you play on PS5?" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Elden Ring" })).toBeChecked();
    await user.selectOptions(screen.getByRole("combobox"), "1145360");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(answerRemotePlay).toHaveBeenCalledWith(1, "1145360"));
    expect(toast).toHaveBeenCalledWith("Saved 1h 12m of Hades on PS5.");
    expect(onClose).toHaveBeenCalled();
  });

  it("a failed save shows an alert in the dialog and keeps it open", async () => {
    const user = userEvent.setup();
    const toast = vi.fn();
    const onClose = vi.fn();
    wrap({ ...fixtureApi(), answerRemotePlay: () => Promise.reject(new Error("Disk busy.")) }, toast, <RemotePlayDialog id={1} onClose={onClose} />);
    await screen.findByRole("dialog", { name: "What did you play on PS5?" });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Disk busy.");
    expect(onClose).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Save" })).toBeEnabled();
  });

  it("an unofficial streaming app is tagged where its question shows", async () => {
    const api = fixtureApi();
    const [q] = await api.getRemotePlayQuestions();
    const tagged = { ...api, getRemotePlayQuestions: () => Promise.resolve(q ? [{ ...q, tag: "Unofficial · Experimental" }] : []) };
    wrap(tagged, vi.fn(), <RemotePlayDialog id={1} onClose={vi.fn()} />);
    expect(await screen.findByText("Unofficial · Experimental")).toHaveClass("m-unofficial");
  });

  it("the card's ··· menu starts the streaming app for a game already played on the console", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const playRemote = vi.fn(api.playRemote);
    const toast = vi.fn();
    wrap({ ...api, playRemote }, toast, <MoreMenu appid="local:elden-ring" name="Elden Ring" hidden={false} wishlist={false} scope="computer" mutations={{} as CardMutations} onAddCloud={vi.fn()} />);
    await user.click(await screen.findByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Play on PS5 (PS Remote Play)" }));
    expect(playRemote).toHaveBeenCalledWith("local:elden-ring", "ps_remote_play");
    await waitFor(() => expect(toast).toHaveBeenCalledWith("Starting PS Remote Play. Moth records it on PS5 for Elden Ring until you close it."));
  });
});
