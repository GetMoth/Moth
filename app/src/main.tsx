import { StrictMode, Suspense, lazy } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { ApiContext, detectApi } from "./api";
import { startCovers } from "./api/covers";
import { applyDisplayPrefs } from "./shell/prefs";
import { RootBoundary } from "./shell/ScreenBoundary";
import { ToastProvider } from "./components/Toast";
import { FrameMeter } from "./shell/FrameMeter";
import { loadDevPacks, loadPacks, watchPacks } from "./themes/loadPacks";
import { setPseudoLocale, setUiCopy } from "./i18n/t";
import "./styles/fonts";
import "./styles/index.css";

const api = await detectApi();
performance.mark("moth:api");
const locale = api.setDeviceLocale(navigator.language).catch(() => undefined);
const [prefs, copy] = await Promise.all([
  locale.then(() => api.getShellPrefs().catch(() => null)),
  locale.then(() => api.uiCopy().catch(() => ({}))),
  startCovers(api),
  loadPacks(api),
  loadDevPacks(),
]);
watchPacks(api);
if (prefs) applyDisplayPrefs(prefs.display);
setUiCopy(copy, prefs?.language);
document.documentElement.lang = prefs?.language ?? "en";
document.documentElement.dir = prefs?.rtl ? "rtl" : "ltr";
const needsWorldFonts = ["ja", "ko", "zh", "ar", "he"].includes(prefs?.language ?? "en");
if (needsWorldFonts) await import("./styles/fontsWorld");
else (window.requestIdleCallback ?? ((f: () => void) => setTimeout(f, 200)))(() => void import("./styles/fontsWorld"));
if (import.meta.env.DEV) {
  const q = new URLSearchParams(location.search);
  const lang = q.get("lang");
  if (lang === "long") setPseudoLocale(true);
  else if (lang) {
    const catalogues = import.meta.glob<Record<string, string>>("../../moth-core/src/i18n/catalogues/ui/*.json", { import: "default" });
    const load = catalogues[`../../moth-core/src/i18n/catalogues/ui/${lang}.json`];
    if (load) {
      setUiCopy(await load(), lang);
      document.documentElement.lang = lang;
      document.documentElement.dir = ["ar", "he"].includes(lang) ? "rtl" : "ltr";
    }
  }
  if (q.get("dir") === "rtl") document.documentElement.dir = "rtl";
}

const Gallery =
  import.meta.env.DEV && location.pathname === "/gallery"
    ? lazy(() => import("./gallery/Gallery"))
    : import.meta.env.DEV && location.pathname === "/mock"
      ? lazy(() => import("./mock/Mock"))
      : null;
if (import.meta.env.DEV) {
  const mock = new URLSearchParams(location.search).get("mock");
  if (mock) {
    document.documentElement.dataset.mock = mock;
    await import("./mock/mock.css"); if (mock.startsWith("goal-")) void import("./mock/inject");
  }
}

performance.mark("moth:render");
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ApiContext.Provider value={api}>
      <RootBoundary api={api}>
        <ToastProvider>
          {Gallery ? (
            <Suspense fallback={null}>
              <Gallery />
            </Suspense>
          ) : (
            <App prefs={prefs} />
          )}
        </ToastProvider>
        <FrameMeter />
      </RootBoundary>
    </ApiContext.Provider>
  </StrictMode>,
);
