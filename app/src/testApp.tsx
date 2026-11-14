import { render } from "@testing-library/react";
import App from "./App";
import { ApiContext, type MothApi } from "./api";
import { fixtureApi } from "./api/fixture";
import { ToastProvider } from "./components/Toast";
import type { ShellPrefs } from "./bindings/ShellPrefs";
import type { Screen } from "./shell/screens";

export type Overrides = Partial<MothApi>;

export function testApi(overrides: Overrides = {}): MothApi {
  return { ...fixtureApi(), getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }), getLiveStatus: () => Promise.resolve({ alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null }), ...overrides };
}

export function renderApp(screen: Screen, overrides: Overrides = {}, prefs?: ShellPrefs) {
  const api = testApi(overrides);
  const view = render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <App showSplash={false} initialScreen={screen} prefs={prefs} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return { api, ...view };
}
