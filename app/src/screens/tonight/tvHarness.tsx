import { act, render } from "@testing-library/react";
import type { MutableRefObject } from "react";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { dispatchPad } from "../../pad/padActions";
import { PadProvider } from "../../pad/PadProvider";
import type { PadButton, PadKind } from "../../pad/padState";
import { ProfileProvider } from "../../shell/ProfileProvider";
import type { ShellApi } from "../../shell/context";
import { ShellProbe } from "./ShellProbe";
import { DisplayProvider } from "../../shell/DisplayProvider";
import { FirstRunGateProvider } from "../../shell/FirstRunGateProvider";
import { LiveProvider } from "../../shell/LiveProvider";
import { OverlayProvider } from "../../shell/overlays";
import { PrefsProvider } from "../../shell/PrefsProvider";
import { Shell } from "../../shell/Shell";
import { ShellProvider } from "../../shell/ShellProvider";
import { SyncProvider } from "../../shell/SyncProvider";
import type { Screen } from "../../shell/screens";

/** The whole app in TV mode with the fixture API; `press` sends a pad button through the real pad table. */
export function renderTv(overrides: Partial<MothApi> = {}, screen: Screen = "tonight") {
  const base = fixtureApi();
  const api: MothApi = { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), ...overrides };
  const shell: MutableRefObject<ShellApi | null> = { current: null };
  const view = render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <PrefsProvider>
          <DisplayProvider search="?tv=1" ua="x" deck={false}>
            <ShellProvider initialScreen={screen}>
              <PadProvider>
                <ProfileProvider>
                  <FirstRunGateProvider initial={false}>
                    <SyncProvider>
                      <OverlayProvider firstRunDue={false}>
                        <LiveProvider>
                          <ShellProbe onShell={(api) => (shell.current = api)} />
                          <Shell showSplash={false} />
                        </LiveProvider>
                      </OverlayProvider>
                    </SyncProvider>
                  </FirstRunGateProvider>
                </ProfileProvider>
              </PadProvider>
            </ShellProvider>
          </DisplayProvider>
        </PrefsProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  const press = (button: PadButton, kind: PadKind = "press") => {
    act(() => void dispatchPad({ type: "button", pad: 0, button, kind }, { ctx: () => shell.current!.keyCtx(), doc: document }));
  };
  return { api, base, shell, press, ...view };
}
