import { Fragment, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useApi } from "../../api";
import type { Banner } from "../../bindings/Banner";
import type { NavGroup } from "../../bindings/NavGroup";
import type { SettingsView } from "../../bindings/SettingsView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { promptsFor } from "../../pad/prompts";
import { usePrompts } from "../../pad/usePrompts";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { useOverlays } from "../../shell/overlayContext";
import { About } from "./AboutSection";
import { AutoReports } from "./AutoReports";
import { useAutoReports } from "./useAutoReports";
import { Testing } from "./Testing";
import { Profile } from "./ProfileSection";
import { ArtReport } from "./ArtReport";
import { Section } from "./Section";
import { SgdbKey } from "./SgdbKey";
import { Data } from "./DataSection";
import { ControllerMap } from "./ControllerMap";
import { Help } from "./HelpSection";
import { EmuRows } from "./EmuRows";
import { InstalledRows } from "./InstalledRows";
import { ProtonRow } from "./ProtonRow";
import { Keeps } from "./KeepsSection";
import { OptionGroupSection } from "./OptionGroups";
import { ThemeKey } from "./ThemeKey";
import { Devices, Share } from "./ShareDevices";
import { PhoneGames } from "./PhoneGames";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { SyncStatus } from "./SyncStatus";
import { Stores } from "./StoresSection";
import { PairFlow } from "../pairing/PairFlow";
import { railKeys } from "../library/railKeys";
import { peekSection, rememberGroup, rememberedGroup, takeSection } from "./target";
import { useSettings } from "./useSettings";
import { usePhone } from "../../shell/usePhonePlatform";
import { useSettingsPad } from "./useSettingsPad";
import { t } from "../../i18n/t";

function NotificationBanner({ banner, onAllow }: { banner: Banner; onAllow: () => void }) {
  return (
    <div className="st-banner" role="region" aria-label={banner.title}>
      <Icon name="bell-slash" size={22} />
      <span className="st-row-text">
        <span className="st-row-label">{banner.title}</span>
        <span className="st-row-sub">{banner.sub}</span>
      </span>
      <Button size="sm" onClick={onAllow}>
        {banner.cta}
      </Button>
    </div>
  );
}

const padGroup = (): NavGroup => ({ id: "controller", title: t("Controller map"), icon: "game-controller", sections: ["controller-map"], alert: null });

function groupOf(nav: ReadonlyArray<NavGroup>, section: string): string | null {
  return nav.find((g) => g.sections.includes(section))?.id ?? null;
}

function SettingsNav({ nav, active, onPick }: { nav: ReadonlyArray<NavGroup>; active: string; onPick: (id: string) => void }) {
  const { tv } = useDisplay();
  const stop = nav.some((g) => g.id === active) ? active : nav[0]?.id;
  return (
    <nav className="st-nav" aria-label={t("Settings groups")}>
      <ul className="st-nav-list" onKeyDown={tv ? undefined : railKeys}>
        {nav.map((g) => (
          <li key={g.id}>
            <button type="button" className="st-nav-item" data-group={g.id} aria-current={g.id === active ? "page" : undefined} tabIndex={tv || g.id === stop ? undefined : -1} title={g.alert ?? undefined} onClick={() => onPick(g.id)} onFocus={() => tv && g.id !== active && onPick(g.id)} {...(tv ? { "data-focus-key": `st:nav:${g.id}`, "data-pad-start": g.id === active ? "" : undefined } : {})}>
              <Icon name={g.icon} size={18} />
              <span className="st-nav-label">{g.title}</span>
              {g.alert && (
                <span className="st-nav-dot">
                  <span className="m-sr-only">{g.alert}</span>
                </span>
              )}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}

type Handlers = { auto: ReturnType<typeof useAutoReports>; pick: (key: string, value: string) => void; act: (command: string) => void; change: ReturnType<typeof useSettings>["change"]; reload: () => void; replay: () => void; goto: (group: string) => void; openSync: () => void; pair: () => void };

function SectionFor({ id, view, h }: { id: string; view: SettingsView; h: Handlers }): ReactNode {
  switch (id) {
    case "stores":
      return (
        <>
          <Stores section={view.stores} onChanged={h.reload} />
          <Section head={{ id: "covers", title: t("Covers"), description: t("Where the cover art for your games comes from.") }}>
            <ArtReport />
            <SgdbKey />
          </Section>
        </>
      );
    case "devices":
      return (
        <>
          <Devices section={view.devices} onOpenStatus={h.openSync} onPair={h.pair} />
        </>
      );
    case "share":
      return <Share section={view.share} onPick={h.pick} />;
    case "profile":
      return <Profile section={view.profile} onChange={h.change} />;
    case "data":
      return <Data section={view.data} onReplay={h.replay} onChanged={h.reload} />;
    case "keeps":
      return <Keeps section={view.keeps} />;
    case "about":
      return (
        <>
          <About section={view.about} />
          <Testing />
        </>
      );
    case "help":
      return (
        <>
          <Help section={view.help} />
        </>
      );
    case "controller-map":
      return <ControllerMap />;
    default: {
      const group = view.groups.find((g) => g.id === id);
      return group ? <OptionGroupSection group={group} onPick={h.pick} onAct={h.act} after={group.rows.some((r) => r.key === "theme") ? { theme: <ThemeKey support={view.data.links.some((l) => l.id === "support")} onChanged={h.reload} /> } : undefined} extra={
            id === "tracking" && view.phone ? (
              <PhoneGames link />
            ) : id === "tracking" ? (
              <>
                <ProtonRow />
                <InstalledRows />
                <EmuRows />
                <PhoneGames />
              </>
            ) : id === "privacy" && h.auto.view ? (
              <AutoReports view={h.auto.view} onChanged={h.auto.reload} />
            ) : undefined
          } /> : null;
    }
  }
}

export function Settings() {
  const api = useApi();
  const shell = useShell();
  const phoneLayout = usePhone();
  const { tv } = useDisplay();
  const overlays = useOverlays();
  const toast = useToast();
  const { view, error, change, reload } = useSettings();
  const reloadRef = useRef(reload);
  useEffect(() => {
    reloadRef.current = reload;
  });
  useEffect(() => {
    const t = setInterval(() => reloadRef.current(), 60_000);
    return () => clearInterval(t);
  }, []);
  const [chosen, setChosen] = useState<string | null>(() => shell.requestedTab("settings"));
  const [section, setSection] = useState(takeSection);
  const [syncOpen, setSyncOpen] = useState(false);
  if (section === "sync") {
    setSection(null);
    setSyncOpen(true);
  }
  const scrolled = useRef<string | null>(null);
  const { clearTab, requestedTab, navToken } = shell;
  const [seenToken, setSeenToken] = useState(navToken);
  if (seenToken !== navToken) {
    setSeenToken(navToken);
    const tab = requestedTab("settings");
    const wanted = peekSection();
    if (tab || wanted) {
      setChosen(tab);
      setSection(wanted);
      setSyncOpen(false);
    }
  }
  useEffect(() => {
    takeSection();
    clearTab();
  }, [navToken, clearTab]);
  const nav = useMemo(() => (view ? (tv ? [...view.nav, padGroup()] : view.nav) : []), [view, tv]);
  const chosenId = chosen && view ? (view.nav.some((g) => g.id === chosen) ? chosen : groupOf(view.nav, chosen)) : chosen;
  const wantedId = chosenId ?? (section && view ? groupOf(view.nav, section) : null) ?? rememberedGroup();
  const shown = nav.find((g) => g.id === wantedId) ?? nav[0] ?? null;
  const { attach, rows } = useSettingsPad(shown?.id ?? "");
  usePrompts("page", promptsFor("settings", { rows, connectors: shown?.id === "stores" }));
  const [confirming, setConfirming] = useState(false);
  const [pairing, setPairing] = useState(false);
  const auto = useAutoReports(view);
  const set = (key: string, value: string) => void change(() => api.setSetting(key, value)).then((ok) => (ok && key === "language" ? window.location.reload() : auto.reload()));
  const pick = (key: string, value: string) => {
    if (key !== "auto_reports" || value !== "on") return set(key, value);
    auto.fresh().then(
      (v) => (v.confirmed ? set(key, value) : setConfirming(true)),
      (e: unknown) => toast(messageOf(e)),
    );
  };
  const confirmAuto = () => {
    setConfirming(false);
    api.confirmAutoReports().then(() => set("auto_reports", "on"), (e: unknown) => toast(messageOf(e)));
  };
  const act = (command: string) => {
    if (command === "restart_watcher") void api.restartWatcher().then(reload, reload);
  };
  const choose = (id: string) => {
    rememberGroup(id);
    setChosen(id);
  };

  useEffect(() => {
    if (!view || !section || scrolled.current === section) return;
    scrolled.current = section;
    document.getElementById(`st-${section}`)?.scrollIntoView?.({ block: "start" });
  }, [view, section]);

  const listOnPhone = !!view?.phone && phoneLayout && !chosenId && !section;
  useEffect(() => {
    if (listOnPhone) shell.go("you");
  }, [listOnPhone, shell]);

  if (!view) {
    return (
      <section className="st-page" aria-labelledby="st-title" ref={attach}>
        <h1 id="st-title" className="t-page-h1">
          {t("Settings")}
        </h1>
        {error && <p role="alert" className="st-note">{error}</p>}
      </section>
    );
  }

  const pairDialog = pairing && (
    <PairFlow
      onClose={() => {
        setPairing(false);
        reload();
        shell.bumpRevision();
      }}
    />
  );
  if (syncOpen) return (
    <>
      <SyncStatus onBack={() => setSyncOpen(false)} onPair={() => setPairing(true)} />
      {pairDialog}
    </>
  );
  const active = shown ?? { id: "", title: view.title, icon: "", sections: [], alert: null };
  const phone = phoneLayout;
  const handlers: Handlers = { auto, pick, act, change, reload, replay: () => void overlays.replaySetup(), goto: choose, openSync: () => setSyncOpen(true), pair: () => setPairing(true) };
  if (phone && !chosenId && !section) {
    return (
      <section className="st-page st-phone" aria-labelledby="st-title" ref={attach}>
        <header className="st-title">
          <div className="st-title-row">
            <h1 id="st-title" className="t-page-h1">
              {view.title}
            </h1>
          </div>
        </header>
        {view.banner && <NotificationBanner banner={view.banner} onAllow={() => void overlays.ensureNotifications({ kind: "settings" }).then(reload)} />}
        <nav className="st-phone-list" aria-label={t("Settings groups")}>
          {nav.map((g) => (
            <button key={g.id} type="button" className="st-phone-row" data-group={g.id} onClick={() => choose(g.id)}>
              <Icon name={g.icon} size={18} />
              <span className="st-phone-label">{g.title}</span>
              {g.alert && <span className="st-nav-dot"><span className="m-sr-only">{g.alert}</span></span>}
              <Icon name="caret-right" size={16} />
            </button>
          ))}
        </nav>
        {view.computer_note && (
          <p className="st-phone-note">
            <Icon name="desktop" size={16} />
            {view.computer_note}
          </p>
        )}
        {pairDialog}
      </section>
    );
  }
  return (
    <section className="st-page" aria-labelledby="st-title" ref={attach} data-phone-group={phone || undefined}>
      {phone && (
        <Button variant="ghost" icon="caret-left" className="st-phone-back" onClick={() => (setChosen(null), setSection(null), view.phone && shell.go("you"))}>
          {view.phone ? t("You") : view.title}
        </Button>
      )}
      <header className="st-title">
        <div className="st-title-row">
          <h1 id="st-title" className="t-page-h1">
            {view.title}
          </h1>
        </div>
        <p>{view.subtitle}</p>
      </header>
      {view.banner && <NotificationBanner banner={view.banner} onAllow={() => void overlays.ensureNotifications({ kind: "settings" }).then(reload)} />}
      <div className="st-layout">
        {!phone && <SettingsNav nav={nav} active={active.id} onPick={choose} />}
        <div className="st-group" data-group={active.id}>
          {active.sections.map((id) => (
            <Fragment key={id}>
              <SectionFor id={id} view={view} h={handlers} />
            </Fragment>
          ))}
        </div>
      </div>
      {pairDialog}
      {confirming && auto.view && (
        <Dialog
          title={auto.view.confirm_title}
          onClose={() => setConfirming(false)}
          actions={
            <>
              <Button variant="ghost" onClick={() => setConfirming(false)}>
                {auto.view.cancel_cta}
              </Button>
              <Button onClick={confirmAuto}>{auto.view.confirm_cta}</Button>
            </>
          }
        >
          <ul className="rp-confirm">
            {auto.view.confirm_lines.map((l) => (
              <li key={l.label}>
                <strong>{l.label}</strong>
                <span>{l.text}</span>
              </li>
            ))}
          </ul>
        </Dialog>
      )}
    </section>
  );
}
