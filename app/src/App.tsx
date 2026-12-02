import type { ShellPrefs } from "./bindings/ShellPrefs";
import { ProfileProvider } from "./shell/ProfileProvider";
import { DisplayProvider } from "./shell/DisplayProvider";
import { FirstRunGateProvider } from "./shell/FirstRunGateProvider";
import { LiveProvider } from "./shell/LiveProvider";
import { PadProvider } from "./pad/PadProvider";
import { OverlayProvider } from "./shell/overlays";
import { PrefsProvider } from "./shell/PrefsProvider";
import { Shell } from "./shell/Shell";
import { ShellProvider } from "./shell/ShellProvider";
import { SyncProvider } from "./shell/SyncProvider";
import type { Screen } from "./shell/screens";

export type AppProps = { initialScreen?: Screen; showSplash?: boolean; prefs?: ShellPrefs | null };

export default function App({ initialScreen, showSplash, prefs }: AppProps) {
  return (
    <PrefsProvider initial={prefs?.display}>
      <DisplayProvider>
        <ShellProvider initialScreen={initialScreen}>
          <PadProvider>
            <ProfileProvider>
              <FirstRunGateProvider initial={prefs?.first_run_due ?? false}>
                <SyncProvider>
                  <OverlayProvider firstRunDue={prefs?.first_run_due ?? false}>
                    <LiveProvider>
                      <Shell showSplash={showSplash} />
                    </LiveProvider>
                  </OverlayProvider>
                </SyncProvider>
              </FirstRunGateProvider>
            </ProfileProvider>
          </PadProvider>
        </ShellProvider>
      </DisplayProvider>
    </PrefsProvider>
  );
}
