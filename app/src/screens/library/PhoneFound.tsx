import { useCallback, useEffect, useRef, useState } from "react";
import type { PhoneFoundApp } from "../../bindings/PhoneFoundApp";
import type { PhoneFoundView } from "../../bindings/PhoneFoundView";
import { useApi } from "../../api/context";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { useFocusTrap } from "../../components/useFocusTrap";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { t, tp } from "../../i18n/t";

type Choice = "same" | "new";

/** Only what Android marks as a game is suggested; every other app stays out of the sheet. */
const gamesOf = (view: PhoneFoundView) => view.apps.filter((a) => a.is_game);

function AppIcon({ app }: { app: PhoneFoundApp }) {
  useCoverUrlsVersion();
  const cover = app.matched;
  return (
    <span
      className="pf-icon"
      aria-hidden="true"
      style={{
        backgroundImage: cover
          ? coverImage(cover.name, cover.appid)
          : coverImage(app.label),
      }}
    />
  );
}

function Row({
  app,
  on,
  choice,
  onTick,
  onChoice,
}: {
  app: PhoneFoundApp;
  on: boolean;
  choice: Choice;
  onTick: () => void;
  onChoice: (c: Choice) => void;
}) {
  useCoverUrlsVersion();
  return (
    <div className="pf-row" data-game={app.is_game}>
      <AppIcon app={app} />
      <span className="pf-name">{app.label}</span>
      <span className="pf-use">
        {app.hours_label
          ? t("{} this week", app.hours_label)
          : t("Not played this week")}
      </span>
      <label className="pf-tick">
        <input
          type="checkbox"
          checked={on}
          onChange={onTick}
          aria-label={t("Add {}", app.label)}
        />
      </label>
      {on && app.matched ? (
        <span className="pf-same">
          <span
            className="pf-same-cover"
            aria-hidden="true"
            style={{
              backgroundImage: coverImage(app.matched.name, app.matched.appid),
            }}
          />
          <span className="pf-same-text">
            {choice === "same" ? app.add_note : t("Adds as a new game")}
          </span>
          <span
            role="radiogroup"
            aria-label={t("How to add {}", app.label)}
            className="pf-seg"
          >
            <button
              type="button"
              role="radio"
              aria-checked={choice === "same"}
              onClick={() => onChoice("same")}
            >
              {t("Same game")}
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={choice === "new"}
              onClick={() => onChoice("new")}
            >
              {t("Separate")}
            </button>
          </span>
        </span>
      ) : on ? (
        <span className="pf-note">{app.add_note}</span>
      ) : null}
    </div>
  );
}

export function FoundSheet({
  view,
  onClose,
  onAdded = onClose,
  onView,
}: {
  view: PhoneFoundView;
  onClose: () => void;
  onAdded?: () => void;
  onView: (v: PhoneFoundView) => void;
}) {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose);
  const apps = gamesOf(view);
  const [ticked, setTicked] = useState<Record<string, boolean>>(() =>
    Object.fromEntries(apps.map((a) => [a.package, a.ticked])),
  );
  const [choice, setChoice] = useState<Record<string, Choice>>({});
  const [busy, setBusy] = useState(false);
  const picked = apps.filter((a) => ticked[a.package]);
  const unpicked = apps.filter((a) => !ticked[a.package]);
  const add = () => {
    setBusy(true);
    const items = picked.map((a) => ({
      package: a.package,
      label: a.label,
      choice:
        a.matched && (choice[a.package] ?? "same") === "same"
          ? { kind: "same_game" as const, appid: a.matched.appid }
          : { kind: "new_game" as const },
    }));
    api.addPhoneGames(items).then(
      (r) => {
        onView(r.found);
        shell.bumpRevision();
        toast(r.toast);
        onAdded();
      },
      (e: unknown) => {
        toast(messageOf(e));
        setBusy(false);
      },
    );
  };
  const dismiss = () => {
    const packages = unpicked.map((a) => a.package);
    if (!packages.length) return;
    setBusy(true);
    api.dismissPhoneApps(packages).then(
      (v) => {
        onView(v);
        toast(
          tp(packages.length, "{} app marked as not a game.", "{} apps marked as not games."),
          {
            undo: () =>
              void api
                .restorePhoneApps(packages)
                .then(onView, (e: unknown) => toast(messageOf(e))),
          },
        );
        setBusy(false);
      },
      (e: unknown) => {
        toast(messageOf(e));
        setBusy(false);
      },
    );
  };
  return (
    <>
      <div className="pf-backdrop" onClick={onClose} />
      <div
        ref={ref}
        className="pf-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="pf-title"
        tabIndex={-1}
      >
        <span className="pf-grab" aria-hidden="true" />
        <h2 id="pf-title" className="pf-title">
          {t("Games on this phone")}
        </h2>
        <p className="pf-sub">
          {t("Games Moth found on your phone. Untick any you don't want.")}
        </p>
        <div className="pf-list">
          {apps.map((a) => (
            <Row
              key={a.package}
              app={a}
              on={!!ticked[a.package]}
              choice={choice[a.package] ?? "same"}
              onTick={() =>
                setTicked({ ...ticked, [a.package]: !ticked[a.package] })
              }
              onChoice={(c) => setChoice({ ...choice, [a.package]: c })}
            />
          ))}
        </div>
        <div className="pf-actions">
          <Button
            variant="primary"
            disabled={busy || picked.length === 0}
            onClick={add}
          >
            {tp(picked.length, "Add {} game", "Add {} games")}
          </Button>
          <Button
            variant="secondary"
            disabled={busy || unpicked.length === 0}
            onClick={dismiss}
          >
            {t("Not games")}
          </Button>
        </div>
      </div>
    </>
  );
}

/** Phone Library: "Found on this phone · N" above the grid, opening the tick-and-add sheet. Shows only when there is something to add. */
export function PhoneFound() {
  const api = useApi();
  const { revision } = useShell();
  const [view, setView] = useState<PhoneFoundView | null>(null);
  const [open, setOpen] = useState(false);
  const load = useCallback(
    () => api.getPhoneFound().then(setView, () => setView(null)),
    [api],
  );
  useEffect(() => {
    void load();
  }, [load, revision]);
  if (
    !view ||
    !view.available ||
    view.count === 0 ||
    gamesOf(view).length === 0
  )
    return null;
  return (
    <>
      <button
        type="button"
        className="pf-found"
        onClick={() => setOpen(true)}
        aria-haspopup="dialog"
      >
        <Icon name="device-mobile" size={18} />
        <span className="pf-found-label">{view.count_label}</span>
        <span className="pf-found-icons" aria-hidden="true">
          {gamesOf(view)
            .slice(0, 3)
            .map((a) => (
              <AppIcon key={a.package} app={a} />
            ))}
        </span>
        <Icon name="caret-right" size={16} />
      </button>
      {open && (
        <FoundSheet
          view={view}
          onClose={() => setOpen(false)}
          onView={setView}
        />
      )}
    </>
  );
}
