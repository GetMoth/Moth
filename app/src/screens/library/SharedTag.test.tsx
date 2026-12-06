import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { CardHeader as Header } from "../../bindings/CardHeader";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import shared from "../../api/fixtures/cards/balatro-shared.json";
import plain from "../../api/fixtures/cards/balatro-endless.json";
import { CardHeader } from "../card/CardHeader";
import { Library } from "./Library";

const BALATRO = "2379780";

function library(query: string) {
  window.history.replaceState(null, "", `/${query}`);
  localStorage.setItem("moth.library.prefs", JSON.stringify({ collapsed: [] }));
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <Library />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

const tile = (appid: string) => document.querySelector(`.lb-tile[data-appid="${appid}"]`);

afterEach(() => {
  window.history.replaceState(null, "", "/");
  localStorage.clear();
});

describe("Shared tag", () => {
  it("a family-shared Steam game shows a Shared pill in the flag row and a chip for the phone cover", async () => {
    library("?shared=1");
    await waitFor(() => expect(tile(BALATRO)).not.toBeNull());
    const pill = tile(BALATRO)!.querySelector(".lb-flags .lb-shared");
    expect(pill).toHaveTextContent("Shared");
    expect(pill).toHaveAttribute("title", "Shared with you by family on Steam");
    expect(tile(BALATRO)!.querySelector(".lb-shared-chip")).toHaveTextContent("Shared");
    expect(document.querySelectorAll(".lb-flags .lb-shared")).toHaveLength(4);
  });

  it("without a key nothing is shared, so no tile carries the tag", async () => {
    library("");
    await waitFor(() => expect(tile(BALATRO)).not.toBeNull());
    expect(document.querySelector(".lb-shared")).toBeNull();
  });

  it("the game card says where the game comes from, in Rust's words", () => {
    render(<CardHeader header={shared.header as Header} status={null} onClose={() => undefined} />);
    expect(document.querySelector(".cd-shared")).toHaveTextContent("SharedFrom a family member's Steam library");
    expect(screen.getByText("Shared")).toHaveClass("lb-shared");
  });

  it("a game of the person's own has no shared line", () => {
    render(<CardHeader header={plain.header as Header} status={null} onClose={() => undefined} />);
    expect(document.querySelector(".cd-shared")).toBeNull();
  });
});
