import { Fragment, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useApi } from "../../api";
import type { Banner } from "../../bindings/Banner";
import type { NavGroup } from "../../bindings/NavGroup";
import type { SettingsView } from "../../bindings/SettingsView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { promptsFor } from "../../pad/prompts";
import { usePrompts } from "../../pad/usePrompts";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { useOverlays } from "../../shell/overlayContext";
import { About, AboutMore } from "./AboutSection";
import { AutoReports } from "./AutoReports";
import { useAutoReports } from "./useAutoReports";
import { Testing } from "./Testing";
import { Profile, ProfileSummary } from "./ProfileSection";
import { CoversRows, PricesRows } from "./ExtraSources";
import { DetailRow, LinkRow, Rows } from "./detail";
import { DetailContext, type DetailTarget } from "./detailContext";
import { IgdbKey } from "./IgdbKey";
import { LauncherRows } from "./LauncherRows";
import { SgdbKey } from "./SgdbKey";
import { PricesKey } from "./PricesKey";
import { Data } from "./DataSection";
import { ControllerMap } from "./ControllerMap";
import { Help } from "./HelpSection";
import { EmuRows } from "./EmuRows";
import { InstalledRows } from "./InstalledRows";
import { ProtonRow } from "./ProtonRow";
import { SaveBackupRows } from "./SaveBackupRows";
import { Keeps } from "./KeepsSection";
import { OptionGroupSection } from "./OptionGroups";
import { ThemeKey } from "./ThemeKey";
import { Devices, Share } from "./ShareDevices";
import { PhoneGames } from "./PhoneGames";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { SyncStatus } from "./SyncStatus";
import { Stores } from "./StoresSection";
import { SetupCard } from "./SetupCard";
import { PairFlow } from "../pairing/PairFlow";
import { railKeys } from "../library/railKeys";
import { buildSettingsIndex, filterSettingsIndex, type SettingsEntry } from "./settingsIndex";
import { peekDetail, peekSection, rememberGroup, rememberedGroup, takeDetail, takeSection } from "./target";
import { useSettings } from "./useSettings";
import { usePhone } from "../../shell/usePhonePlatform";
import { useSettingsPad } from "./useSettingsPad";
import { t, tp } from "../../i18n/t";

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

const opensSync = (wanted: string | null) => wanted === "sync" || wanted === "pair";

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

type Handlers = { auto: ReturnType<typeof useAutoReports>; pick: (key: string, value: string) => void; act: (command: string) => void; change: ReturnType<typeof useSettings>["change"]; reload: () => void; replay: () => void; goto: (group: string) => void; openSync: () => void; pair: () => void; pairFolder: () => void; openLink: (url: string) => void };

const GUIDE = "https://getmoth.app/guide";
const GUIDES: ReadonlyArray<[string, () => string]> = [
  ["", () => t("Getting started")],
  ["#stores", () => t("Connecting stores")],
  ["#pairing", () => t("Pairing devices")],
  ["#controllers", () => t("Controllers and TV")],
];

function OptionsFor({ id, view, h }: { id: string; view: SettingsView; h: Handlers }) {
  const group = view.groups.find((g) => g.id === id);
  if (!group || group.rows.length === 0) return null;
  const theme = group.rows.some((r) => r.key === "theme");
  return (
    <OptionGroupSection
      group={group}
      onPick={h.pick}
      onAct={h.act}
      after={theme ? { theme: <DetailRow id="theme-key" label={t("Have a theme key?")} tone="action" /> } : undefined}
      extra={id === "privacy" && h.auto.view ? <AutoReports view={h.auto.view} onChanged={h.auto.reload} /> : undefined}
    />
  );
}

function SectionFor({ id, view, h }: { id: string; view: SettingsView; h: Handlers }): ReactNode {
  switch (id) {
    case "stores":
      return <Stores section={view.stores} onChanged={h.reload} />;
    case "prices":
      return <PricesRows />;
    case "covers":
      return <CoversRows />;
    case "devices":
      return <Devices section={view.devices} onOpenStatus={h.openSync} onPair={h.pair} onPairFolder={h.pairFolder} />;
    case "game_sources":
      return view.phone ? (
        <Rows id="game_sources">
          <PhoneGames link />
        </Rows>
      ) : (
        <>
          <Rows id="game_sources" title={t("Where games come from")}>
            <DetailRow id="installed" label={t("Installed games and game folders")} />
            <DetailRow id="emulated" label={t("Emulated games")} />
            <DetailRow id="proton" label={t("Windows games (Proton)")} />
            <DetailRow id="phone-apps" label={t("Phone apps")} />
          </Rows>
          <Rows id="backups">
            <DetailRow id="backups" label={t("Save backups")} />
          </Rows>
        </>
      );
    case "share":
      return (
        <Rows id="share">
          <DetailRow id="share" label={view.share.head.title} value={t("{} of {}", view.share.toggles.filter((x) => x.on).length, view.share.toggles.length)} />
        </Rows>
      );
    case "profile":
      return <ProfileSummary section={view.profile} />;
    case "data":
      return (
        <Rows id="data" title={view.data.head.title}>
          <DetailRow id="data" label={t("Back up, export or import")} />
          <DetailRow id="keeps" label={view.keeps.head.title} />
        </Rows>
      );
    case "keeps":
      return null;
    case "guides":
      return (
        <Rows id="guides" title={t("Guides")}>
          {GUIDES.map(([hash, label]) => (
            <LinkRow key={hash} label={label()} onOpen={() => h.openLink(GUIDE + hash)} />
          ))}
          <LinkRow label={t("All guides")} value="getmoth.app/guide" onOpen={() => h.openLink(GUIDE)} />
        </Rows>
      );
    case "about":
      return (
        <About section={view.about}>
          <Testing />
        </About>
      );
    case "help":
      return <Help section={view.help} />;
    case "controller-map":
      return <ControllerMap />;
    default:
      return <OptionsFor id={id} view={view} h={h} />;
  }
}

/** The page behind a detail row: today's full controls for that one thing. */
function DetailFor({ id, view, h }: { id: string; view: SettingsView; h: Handlers }): ReactNode {
  if (id.startsWith("store:")) return <Stores section={view.stores} onChanged={h.reload} only={id.slice(6)} />;
  switch (id) {
    case "profile":
      return <Profile section={view.profile} onChange={h.change} />;
    case "launchers":
      return (
        <Rows id="launchers">
          <LauncherRows />
        </Rows>
      );
    case "installed":
      return (
        <Rows id="installed">
          <InstalledRows />
        </Rows>
      );
    case "emulated":
      return (
        <Rows id="emulated">
          <EmuRows />
        </Rows>
      );
    case "proton":
      return (
        <Rows id="proton">
          <ProtonRow />
        </Rows>
      );
    case "phone-apps":
      return (
        <Rows id="phone-apps">
          <PhoneGames />
        </Rows>
      );
    case "backups":
      return (
        <Rows id="backups">
          <SaveBackupRows />
        </Rows>
      );
    case "theme-key":
      return (
        <Rows id="theme-key">
          <ThemeKey support={view.data.links.some((l) => l.id === "support")} onChanged={h.reload} />
        </Rows>
      );
    case "prices":
      return (
        <Rows id="prices-key">
          <PricesKey />
        </Rows>
      );
    case "sgdb":
      return (
        <Rows id="sgdb">
          <SgdbKey />
        </Rows>
      );
    case "igdb":
      return (
        <Rows id="igdb">
          <IgdbKey />
        </Rows>
      );
    case "share":
      return <Share section={view.share} onPick={h.pick} />;
    case "data":
      return <Data section={view.data} onReplay={h.replay} onChanged={h.reload} />;
    case "keeps":
      return <Keeps section={view.keeps} />;
    case "about-more":
      return <AboutMore section={view.about} />;
    default:
      return null;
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
    const t = setInterval(() => void (document.hidden ? undefined : reloadRef.current()), 60_000);
    return () => clearInterval(t);
  }, []);
  const [chosen, setChosen] = useState<string | null>(() => shell.requestedTab("settings"));
  const [detail, setDetail] = useState<DetailTarget | null>(peekDetail);
  const [search, setSearch] = useState("");
  const [searchIndex, setSearchIndex] = useState(0);
  const searchWrapRef = useRef<HTMLDivElement | null>(null);
  const searchListRef = useRef<HTMLDivElement | null>(null);
  const backRef = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    if (detail) backRef.current?.focus({ preventScroll: true });
  }, [detail]);
  const [opening] = useState(peekSection);
  const [section, setSection] = useState<{ id: string; seq: number } | null>(() => (opening && !opensSync(opening) && !peekDetail() ? { id: opening, seq: 1 } : null));
  const [syncOpen, setSyncOpen] = useState(opensSync(opening));
  const [pairing, setPairing] = useState<false | "network" | "folder">(opening === "pair" ? "network" : false);
  const scrolled = useRef<number | null>(null);
  const { clearTab, requestedTab, navToken } = shell;
  const [seenToken, setSeenToken] = useState(navToken);
  if (seenToken !== navToken) {
    setSeenToken(navToken);
    const tab = requestedTab("settings");
    const wanted = peekSection();
    const wantedDetail = peekDetail();
    if (tab || wanted || wantedDetail) {
      setChosen(tab);
      setSection((prev) => (wantedDetail || !wanted || opensSync(wanted) ? null : { id: wanted, seq: (prev?.seq ?? 0) + 1 }));
      setDetail(wantedDetail);
      setSyncOpen(opensSync(wanted));
      setSearch("");
      setSearchIndex(0);
      if (wanted === "pair") setPairing("network");
    }
  }
  useEffect(() => {
    const tab = requestedTab("settings");
    if (tab) rememberGroup(tab);
    takeSection();
    takeDetail();
    clearTab();
  }, [navToken, clearTab, requestedTab]);
  const nav = useMemo(() => (view ? (tv ? [...view.nav, padGroup()] : view.nav) : []), [view, tv]);
  const searchEntries = useMemo(() => (view ? buildSettingsIndex(view) : []), [view]);
  const searchQuery = search.trim();
  const searchHits = useMemo(() => (searchQuery ? filterSettingsIndex(searchEntries, searchQuery) : []), [searchEntries, searchQuery]);
  const safeSearchIndex = Math.min(searchIndex, Math.max(0, searchHits.length - 1));
  const chosenId = chosen && view ? (view.nav.some((g) => g.id === chosen) ? chosen : groupOf(view.nav, chosen)) : chosen;
  const wantedId = chosenId ?? (section && view ? groupOf(view.nav, section.id) : null) ?? rememberedGroup();
  const shown = nav.find((g) => g.id === wantedId) ?? nav[0] ?? null;
  const { attach, rows } = useSettingsPad(shown?.id ?? "");
  usePrompts("page", promptsFor("settings", { rows, connectors: shown?.id === "stores" }));
  const [confirming, setConfirming] = useState(false);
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
    setSection(null);
    setDetail(null);
  };

  useEffect(() => {
    if (!section) {
      scrolled.current = null;
      return;
    }
    if (!view || scrolled.current === section.seq) return;
    scrolled.current = section.seq;
    const el = document.getElementById(`st-${section.id}`);
    if (!el) return;
    el.scrollIntoView?.({ block: "start" });
    const target = el.querySelector<HTMLElement>("h2") ?? el;
    if (!target.hasAttribute("tabindex")) target.tabIndex = -1;
    target.focus({ preventScroll: true });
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

  if (listOnPhone) return null;

  const pairDialog = pairing && (
    <PairFlow
      mode={pairing}
      onClose={() => {
        setPairing(false);
        reload();
        shell.bumpRevision();
      }}
    />
  );
  if (syncOpen) return (
    <>
      <SyncStatus onBack={() => setSyncOpen(false)} onPair={() => setPairing("network")} />
      {pairDialog}
    </>
  );
  const active = shown ?? { id: "", title: view.title, icon: "", sections: [], alert: null };
  const phone = phoneLayout;
  const handlers: Handlers = { auto, pick, act, change, reload, replay: () => void overlays.replaySetup(), goto: choose, openSync: () => setSyncOpen(true), pair: () => setPairing("network"), pairFolder: () => setPairing("folder"), openLink: (url) => void api.openLink(url).catch((e: unknown) => toast(messageOf(e))) };
  const openHit = (entry: SettingsEntry) => {
    setSearch("");
    setSearchIndex(0);
    rememberGroup(entry.groupId);
    setChosen(entry.groupId);
    setDetail(entry.detail ?? null);
    setSection((prev) => (entry.detail ? null : { id: entry.sectionId, seq: (prev?.seq ?? 0) + 1 }));
  };
  const moveHit = (next: number, focusButton = false) => {
    if (searchHits.length === 0) return;
    const clamped = Math.max(0, Math.min(searchHits.length - 1, next));
    setSearchIndex(clamped);
    const btn = searchListRef.current?.querySelector<HTMLButtonElement>(`[data-hit-index="${clamped}"]`);
    btn?.scrollIntoView?.({ block: "nearest" });
    if (focusButton) btn?.focus();
  };
  const clearSearch = () => {
    setSearch("");
    setSearchIndex(0);
    searchWrapRef.current?.querySelector("input")?.focus();
  };
  const searchBox = !tv && (
    <div className="st-search" ref={searchWrapRef}>
      <Input
        type="search"
        value={search}
        onChange={(e) => {
          setSearch(e.target.value);
          setSearchIndex(0);
        }}
        aria-label={t("Search")}
        placeholder={t("Search")}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Escape" && search) {
            e.preventDefault();
            clearSearch();
          } else if (e.key === "ArrowDown" && searchHits.length > 0) {
            e.preventDefault();
            moveHit(safeSearchIndex + 1);
          } else if (e.key === "ArrowUp" && searchHits.length > 0) {
            e.preventDefault();
            moveHit(safeSearchIndex - 1);
          } else if (e.key === "Enter" && searchHits[safeSearchIndex]) {
            e.preventDefault();
            openHit(searchHits[safeSearchIndex]);
          }
        }}
      />
      {search && (
        <Button variant="ghost" size="sm" iconOnly icon="x" aria-label={t("Clear search")} onClick={clearSearch} />
      )}
    </div>
  );
  const searchResults = searchQuery ? (
    <div className="st-group st-search-results">
      <p className="st-search-count" aria-live="polite">
        {tp(searchHits.length, "{} result", "{} results")}
      </p>
      {searchHits.length > 0 && (
        <div
          id="st-search-list"
          ref={searchListRef}
          className="st-search-list"
          role="listbox"
          aria-label={t("Results")}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              moveHit(safeSearchIndex + 1, true);
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              moveHit(safeSearchIndex - 1, true);
            } else if (e.key === "Home") {
              e.preventDefault();
              moveHit(0, true);
            } else if (e.key === "End") {
              e.preventDefault();
              moveHit(searchHits.length - 1, true);
            }
          }}
        >
          {searchHits.map((entry, i) => (
            <button
              key={entry.id}
              id={`st-search-hit-${i}`}
              data-hit-index={i}
              data-active={i === safeSearchIndex || undefined}
              type="button"
              role="option"
              aria-selected={i === safeSearchIndex}
              className="st-search-hit"
              onMouseEnter={() => setSearchIndex(i)}
              onFocus={() => setSearchIndex(i)}
              onClick={() => openHit(entry)}
            >
              <Icon name={entry.icon} size={18} />
              <span className="st-row-text">
                <span className="st-row-label">{entry.label}</span>
                <span className="st-row-sub">{entry.sub ? `${entry.groupTitle} · ${entry.sub}` : entry.groupTitle}</span>
              </span>
              <Icon name="caret-right" size={16} />
            </button>
          ))}
        </div>
      )}
    </div>
  ) : null;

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
        {searchBox}
        {view.banner && <NotificationBanner banner={view.banner} onAllow={() => void overlays.ensureNotifications({ kind: "settings" }).then(reload)} />}
        <SetupCard view={view} onChanged={reload} />
        {searchResults ?? (
          <>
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
          </>
        )}
        {pairDialog}
      </section>
    );
  }
  return (
    <section className="st-page" aria-labelledby="st-title" ref={attach} data-phone-group={phone || undefined}>
      {phone && (
        <Button variant="ghost" icon="caret-left" className="st-phone-back" onClick={() => (detail ? setDetail(null) : (setChosen(null), setSection(null), view.phone && shell.go("you")))}>
          {detail ? active.title : view.phone ? t("You") : view.title}
        </Button>
      )}
      <header className="st-title">
        <div className="st-title-row">
          <h1 id="st-title" className="t-page-h1">
            {view.title}
          </h1>
          {!phone && searchBox}
        </div>
      </header>
      {phone && searchBox}
      {view.banner && <NotificationBanner banner={view.banner} onAllow={() => void overlays.ensureNotifications({ kind: "settings" }).then(reload)} />}
      {!phone && <SetupCard view={view} onChanged={reload} />}
      <div className="st-layout">
        {!phone && <SettingsNav nav={nav} active={active.id} onPick={(id) => { setSearch(""); setSearchIndex(0); choose(id); }} />}
        <DetailContext.Provider value={setDetail}>
          {searchResults ?? (detail ? (
            <div className="st-group st-detail" data-group={active.id} data-detail={detail.id}>
              <Button ref={backRef} variant="ghost" size="sm" icon="caret-left" className="st-detail-back" onClick={() => setDetail(null)}>
                {active.title}
              </Button>
              <h2 className="st-group-title">{detail.title}</h2>
              <DetailFor id={detail.id} view={view} h={handlers} />
            </div>
          ) : (
            <div className="st-group" data-group={active.id}>
              <h2 className="st-group-title">{active.title}</h2>
              {active.sections.map((id) => (
                <Fragment key={id}>
                  <SectionFor id={id} view={view} h={handlers} />
                </Fragment>
              ))}
            </div>
          ))}
        </DetailContext.Provider>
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
