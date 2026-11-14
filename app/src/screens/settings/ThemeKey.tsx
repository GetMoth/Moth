import { useCallback, useEffect, useId, useState } from "react";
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

/** Settings › Display, under the theme cards: paste a theme key, see the keys held, and (where there is one) the supporter link. */
export function ThemeKey({ support, onChanged }: { support: boolean; onChanged: () => void }) {
  const api = useApi();
  const overlays = useOverlays();
  const field = useId();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ tone: "ok" | "bad"; text: string } | null>(null);
  const [held, setHeld] = useState<LicenceInfo[]>([]);

  const load = useCallback(() => {
    api.listLicences().then(setHeld, () => setHeld([]));
  }, [api]);
  useEffect(load, [load]);

  const add = async () => {
    if (!text.trim() || busy) return;
    setBusy(true);
    try {
      const said = await api.importLicence(text.trim());
      setMsg({ tone: "ok", text: said });
      setText("");
      await loadPacks(api);
      load();
      onChanged();
    } catch (e) {
      setMsg({ tone: "bad", text: messageOf(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="st-row st-key" data-kind="key">
        <span className="st-row-text">
          <label className="st-row-label" htmlFor={field}>{t("Theme key")}</label>
          <span className="st-row-sub">{t("Paste a key to add the themes it includes. Keys stay with your profile and reach your other devices when they sync.")}</span>
        </span>
        <div className="st-key-body">
          <textarea
            id={field}
            className="input st-key-field"
            dir="ltr"
            rows={3}
            spellCheck={false}
            autoComplete="off"
            placeholder="MOTH-LICENCE-1.…"
            value={text}
            aria-invalid={msg?.tone === "bad" || undefined}
            onChange={(e) => {
              setText(e.target.value);
              if (msg?.tone === "bad") setMsg(null);
            }}
          />
          <div className="st-key-actions">
            <Button variant="secondary" icon="key" disabled={!text.trim() || busy} onClick={() => void add()}>
              {t("Add key")}
            </Button>
            {msg && (
              <span className="st-key-msg" data-tone={msg.tone} role={msg.tone === "bad" ? "alert" : "status"}>
                <Icon name={msg.tone === "ok" ? "check-circle" : "warning-circle"} size={16} />
                {msg.text}
              </span>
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
                  <small>{k.until ? t("Valid until {}", until(k.until)) : t("Yours for good")}</small>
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
            <span className="st-row-sub">{t("Moth is free. Supporters get the extra themes as a thank-you.")}</span>
          </span>
          <Button variant="ghost" icon="arrow-square-out" onClick={overlays.openSupport}>
            {t("Open the supporter page")}
          </Button>
        </div>
      )}
    </>
  );
}
