import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useApi } from "../../api";
import { messageOf } from "../../api/errors";
import type { LicenceInfo } from "../../bindings/LicenceInfo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useOverlays } from "../../shell/overlayContext";
import { dateIn, t, uiLang } from "../../i18n/t";
import { loadPacks } from "../../themes/loadPacks";

function kindLabel(kind: string): string {
  if (kind === "member") return t("Member");
  if (kind === "pack") return t("Pack");
  if (kind === "subscriber") return t("Subscriber");
  if (kind === "contributor") return t("Contributor");
  return kind;
}

function until(iso: string): string {
  const d = new Date(`${iso}T12:00:00`);
  const opts: Intl.DateTimeFormatOptions = { day: "numeric", month: "short", year: "numeric" };
  return uiLang() === "en" ? new Intl.DateTimeFormat("en-GB", opts).format(d) : dateIn(d, opts);
}

/** Whether a point in page pixels falls on the element. */
function over(el: HTMLElement | null, x: number, y: number): boolean {
  if (!el) return false;
  const r = el.getBoundingClientRect();
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}

/** Settings › Display, under the theme cards: paste a theme key (or load or drop the key file), see the keys held, and (where there is one) the supporter link. */
export function ThemeKey({ support, onChanged }: { support: boolean; onChanged: () => void }) {
  const api = useApi();
  const overlays = useOverlays();
  const field = useId();
  const drop = useRef<HTMLDivElement>(null);
  const [dragOver, setDragOver] = useState(false);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ tone: "ok" | "bad"; text: string; pasted?: boolean } | null>(null);
  const [packs, setPacks] = useState<{ tone: "ok" | "bad"; text: string; retry?: boolean } | null>(null);
  const [held, setHeld] = useState<LicenceInfo[]>([]);

  const load = useCallback(() => {
    api.listLicences().then(setHeld, () => setHeld([]));
  }, [api]);
  useEffect(load, [load]);

  /** Fetches the packs the new key opens; the line says what happened, or goes away when nothing needed fetching. */
  const download = async () => {
    setPacks({ tone: "ok", text: t("Downloading your themes…") });
    let done;
    try {
      done = await api.downloadThemePacks();
    } catch (e) {
      setPacks({ tone: "bad", text: messageOf(e), retry: true });
      return;
    }
    setPacks(done.message ? { tone: done.failed.length > 0 ? "bad" : "ok", text: done.message, retry: done.failed.length > 0 } : null);
    if (done.added.length) {
      await loadPacks(api);
      onChanged();
    }
  };

  /** Runs one way of adding a key (paste, file, drop); `null` from it means nothing was chosen. */
  const run = async (job: () => Promise<string | null>, pasted: boolean) => {
    if (busy) return;
    setBusy(true);
    let added = false;
    try {
      const said = await job();
      if (said !== null) {
        setMsg({ tone: "ok", text: said });
        if (pasted) setText("");
        await loadPacks(api);
        load();
        onChanged();
        added = true;
      }
    } catch (e) {
      setMsg({ tone: "bad", text: messageOf(e), pasted });
    } finally {
      setBusy(false);
    }
    if (added) await download();
  };

  const add = () => {
    if (text.trim()) void run(() => api.importLicence(text.trim()), true);
  };

  const dropped = useRef(run);
  useEffect(() => {
    dropped.current = run;
  });
  useEffect(
    () =>
      api.onFileDrag((d) => {
        const onField = d.kind !== "leave" && over(drop.current, d.x, d.y);
        setDragOver(d.kind === "over" && onField);
        if (d.kind === "drop" && onField) void dropped.current(() => api.importDroppedLicence(), false);
      }),
    [api],
  );

  return (
    <>
      <div className="st-row st-key" data-kind="key">
        <span className="st-row-text">
          <label className="st-row-label" htmlFor={field}>{t("Theme key")}</label>
          <span className="st-row-sub">{t("Paste a key to add its themes.")}</span>
        </span>
        <div className="st-key-body">
          <div ref={drop} className="st-key-drop" data-over={dragOver || undefined}>
            <textarea
              id={field}
              className="input st-key-field"
              dir="ltr"
              rows={3}
              spellCheck={false}
              autoComplete="off"
              placeholder="MOTH-LICENCE-1.…"
              value={text}
              aria-invalid={(msg?.tone === "bad" && msg.pasted) || undefined}
              onChange={(e) => {
                setText(e.target.value);
                if (msg?.tone === "bad") setMsg(null);
              }}
            />
          </div>
          {msg?.tone === "bad" && (
            <span className="st-key-msg st-key-error" data-tone="bad" role="alert">
              <Icon name="warning-circle" size={16} />
              {msg.text}
            </span>
          )}
          <div className="st-key-actions">
            <Button variant="secondary" icon="key" disabled={!text.trim() || busy} onClick={add}>
              {t("Add key")}
            </Button>
            <button type="button" className="st-key-file" disabled={busy} onClick={() => void run(() => api.loadLicenceFile(), false)}>
              <Icon name="file-arrow-up" size={16} />
              {t("Load from file")}
            </button>
            {msg?.tone === "ok" && (
              <span className="st-key-msg" data-tone="ok" role="status">
                <Icon name="check-circle" size={16} />
                {msg.text}
              </span>
            )}
            {packs && (
              <span className="st-key-msg" data-tone={packs.tone} data-part="packs" role="status">
                <Icon name={packs.tone === "ok" ? "download-simple" : "warning-circle"} size={16} />
                {packs.text}
              </span>
            )}
            {packs?.retry && (
              <button type="button" className="st-key-file" disabled={busy} onClick={() => void download()}>
                {t("Try again")}
              </button>
            )}
          </div>
          {held.length > 0 && (
            <ul className="st-key-list" aria-label={t("Your keys")}>
              {held.map((k, i) => (
                <li key={`${k.kind}-${k.holder}-${k.until ?? "life"}-${i}`}>
                  <Icon name="key" size={16} />
                  <span>
                    <b>{kindLabel(k.kind)}</b> · {k.holder}
                  </span>
                  <small>{k.until ? t("Valid until {}", until(k.until)) : t("No expiry")}</small>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
      {support && (
        <div className="st-row st-support">
          <span className="st-row-text">
            <span className="st-row-label">{t("Support Moth")}</span>
            <span className="st-row-sub">{t("Moth is free. Supporters get the extra themes.")}</span>
          </span>
          <Button variant="ghost" icon="arrow-square-out" onClick={overlays.openSupport}>
            {t("Open the supporter page")}
          </Button>
        </div>
      )}
    </>
  );
}
