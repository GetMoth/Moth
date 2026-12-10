import { useEffect, useRef } from "react";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { NotifyBadge } from "./fxSlots";
import { useShell, type InboxItem } from "./context";
import { useDisplay } from "./display";
import { RecentChanges } from "./RecentChanges";
import { bellLabel, countText, inboxFailed, needCount, useInboxList } from "./inboxText";
import { useReturnFocus } from "./useReturnFocus";
import { t } from "../i18n/t";

export function InboxBell({ showCount = false }: { showCount?: boolean }) {
  const shell = useShell();
  const items = useInboxList();
  const n = needCount(items);
  const { open, toggle, hide } = shell.inbox;
  const label = bellLabel(n, inboxFailed(items));
  const anchor = useRef<HTMLDivElement>(null);
  useReturnFocus(open, anchor, ".m-bell", ".m-inbox");

  return (
    <div ref={anchor} className="m-inbox-anchor">
      <button type="button" className="btn btn-ghost btn-icon m-bell" aria-label={label} title={label} aria-expanded={open} aria-haspopup="dialog" data-has-items={n > 0} onClick={toggle}>
        <Icon name={n ? "bell-ringing" : "bell"} size={19} />
        {n > 0 && !showCount && <NotifyBadge label={label} />}
        {n > 0 && showCount && <span className="m-bell-count">{n}</span>}
      </button>
      {open && (
        <>
          <div className="m-scrim m-scrim-inbox" onClick={hide} />
          <InboxPanel items={items} />
        </>
      )}
    </div>
  );
}

export function InboxPanel({ items }: { items: ReadonlyArray<InboxItem> }) {
  const n = needCount(items);
  const lit = items.findIndex((x) => !x.labelled && x.actions.some((a) => a.primary));
  const failed = inboxFailed(items);
  const { tv } = useDisplay();
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!tv) return;
    const first = panel.current?.querySelector<HTMLElement>(".m-inbox-actions button");
    (first ?? panel.current)?.focus();
  }, [tv]);
  return (
    <div ref={panel} tabIndex={tv ? -1 : undefined} role="dialog" aria-label={t("Notifications")} className="m-inbox">
      <div className="m-inbox-head">
        <span>{t("Notifications")}</span>
        <span>{countText(n, failed)}</span>
      </div>
      {items.map((x, i) => (
        <div key={x.id} className="m-inbox-item">
          {x.leading && <span className="m-inbox-lead">{x.leading}</span>}
          <div className="m-inbox-text">
            <span className="m-inbox-kind" style={x.tone ? { color: x.tone } : undefined}>
              <Icon name={x.icon} />
              {x.kind}
            </span>
            <span className="m-inbox-title">{x.title}</span>
            {x.sub && <span className="m-inbox-sub">{x.sub}</span>}
          </div>
          {x.rows && x.rows.length > 0 && (
            <ul className="m-inbox-rows">
              {x.rows.map((r) => (
                <li key={r.id} className="m-inbox-row">
                  <span className="ss-chip" data-tone="bad">
                    {r.chip}
                  </span>
                  <span className="m-inbox-text">
                    <span className="m-inbox-title">{r.label}</span>
                    <span className="m-inbox-sub">{r.text}</span>
                  </span>
                  {r.action && (
                    <Button size="sm" variant="secondary" icon={r.action.icon} onClick={r.action.run}>
                      {r.action.label}
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          )}
          {x.actions.length > 0 && (
            <div className="m-inbox-actions" data-labelled="true">
              {x.actions.map((a) => (
                <Button key={a.id} size="sm" variant={i !== lit || x.labelled || !a.primary ? "secondary" : "primary"} icon={a.icon} onClick={a.run}>
                  {a.label}
                </Button>
              ))}
            </div>
          )}
        </div>
      ))}
      {n === 0 && !failed && (
        <div className="m-inbox-empty">
          <Icon name="check-circle" className="m-inbox-ok" />
          {t("Nothing to decide.")}
        </div>
      )}
      <RecentChanges />
    </div>
  );
}
