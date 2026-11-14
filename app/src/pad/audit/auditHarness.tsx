import { act, render, waitFor } from "@testing-library/react";
import type { MutableRefObject, ReactNode } from "react";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { DisplayProvider } from "../../shell/DisplayProvider";
import { FirstRunGateProvider } from "../../shell/FirstRunGateProvider";
import { LiveProvider } from "../../shell/LiveProvider";
import { OverlayProvider } from "../../shell/overlays";
import { PrefsProvider } from "../../shell/PrefsProvider";
import { ProfileProvider } from "../../shell/ProfileProvider";
import { Shell } from "../../shell/Shell";
import { ShellProvider } from "../../shell/ShellProvider";
import { SyncProvider } from "../../shell/SyncProvider";
import type { ShellApi } from "../../shell/context";
import type { Screen } from "../../shell/screens";
import { ShellProbe } from "../../screens/tonight/ShellProbe";
import { dispatchPad } from "../padActions";
import { PadProvider } from "../PadProvider";
import { promptList } from "../promptRegistry";
import type { PadButton, PadKind } from "../padState";

export type AuditOptions = { screen?: Screen; query?: string; deck?: boolean; firstRun?: boolean; extra?: ReactNode; overrides?: Partial<MothApi> };

/** The whole app on a pad with the fixture API: `press` sends a button through the real pad table, `bar` reads the hint row, `focus` names the focused element. */
export function mountAudit({ screen: start = "tonight", query = "", deck = false, firstRun = false, extra = null, overrides = {} }: AuditOptions = {}) {
  window.history.replaceState({}, "", `/?tv=1${query ? `&${query}` : ""}`);
  const api: MothApi = { ...fixtureApi(), getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), ...overrides };
  const shell: MutableRefObject<ShellApi | null> = { current: null };
  const view = render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <PrefsProvider>
          <DisplayProvider search="?tv=1" ua="x" deck={deck}>
            <ShellProvider initialScreen={start}>
              <PadProvider>
                <ProfileProvider>
                  <FirstRunGateProvider initial={firstRun}>
                    <SyncProvider>
                      <OverlayProvider firstRunDue={firstRun}>
                        <LiveProvider>
                          <ShellProbe onShell={(a) => (shell.current = a)} />
                          <Shell showSplash={false} />
                          {extra}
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
  const press = (button: PadButton, kind: PadKind = "press") => act(() => void dispatchPad({ type: "button", pad: 0, button, kind }, { ctx: () => shell.current!.keyCtx(), doc: document }));
  return { api, shell, press, ...view };
}

/** The hint row as `button:label` pairs, the same list the bar draws. */
export function hints(shell: MutableRefObject<ShellApi | null>): string[] {
  const api = shell.current!;
  return promptList(api.prompts.snapshot(), api.topLayer).map((q) => `${q.button}:${q.label}`);
}

export function focusName(): string {
  const el = document.activeElement as HTMLElement | null;
  if (!el || el === document.body) return "(none)";
  return (el.getAttribute("aria-label") || el.textContent || el.tagName).trim().replace(/\s+/g, " ").slice(0, 60);
}

export const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 30))));
export const until = (fn: () => void) => waitFor(fn, { timeout: 3000 });
