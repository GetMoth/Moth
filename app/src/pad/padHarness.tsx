import { act, render } from "@testing-library/react";
import type { MutableRefObject, ReactNode } from "react";
import { ShellProbe } from "../screens/tonight/ShellProbe";
import type { ShellApi } from "../shell/context";
import { DisplayProvider } from "../shell/DisplayProvider";
import { ShellProvider } from "../shell/ShellProvider";
import { dispatchPad } from "./padActions";
import type { PadButton } from "./padState";

/** Tests: a piece of UI in TV mode inside a bare shell, with `press` sending pad buttons through the real pad table. */
export function mountPad(ui: ReactNode, { tv = true }: { tv?: boolean } = {}) {
  const shell: MutableRefObject<ShellApi | null> = { current: null };
  const view = render(
    <DisplayProvider search={tv ? "?tv=1" : ""} ua="x" deck={false} applyToDocument={false}>
      <ShellProvider initialScreen="library" captureKeys={false}>
        <ShellProbe onShell={(api) => (shell.current = api)} />
        {ui}
      </ShellProvider>
    </DisplayProvider>,
  );
  const press = (button: PadButton) => act(() => void dispatchPad({ type: "button", pad: 0, button, kind: "press" }, { ctx: () => shell.current!.keyCtx(), doc: document }));
  return { shell, press, ...view };
}
