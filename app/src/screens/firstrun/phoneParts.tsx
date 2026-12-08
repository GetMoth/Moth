import type { ReactNode } from "react";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Dust } from "../../fx";
import { useFocusOnEnter } from "./useLocalProfile";

export function Status({ icon, tone, children }: { icon: string; tone?: "ok" | "busy"; children: ReactNode }) {
  return (
    <p className="pf-status" data-tone={tone} role="status">
      <Icon name={icon} />
      <span>{children}</span>
    </p>
  );
}

export type PhonePrimary = { label: string; icon?: string; onClick: () => void; disabled?: boolean; focus?: boolean };

/** One phone first-run screen: the four-dot row, the head, the screen's own middle, then the primary button, more actions, Skip and Back. */
export function PhoneScreen({
  dots,
  top,
  title,
  body,
  middle,
  primary,
  actions,
  back,
}: {
  dots: ReactNode;
  top?: ReactNode;
  title: string;
  body?: string;
  middle?: ReactNode;
  primary?: PhonePrimary;
  actions?: ReactNode;
  back?: { label: string; onClick: () => void };
}) {
  const ref = useFocusOnEnter<HTMLButtonElement>();
  const icon = primary?.icon;
  return (
    <>
      <Dust n={46} />
      <div className="fr-ps fr-ps-phone pf-phone">
        <div className="pf-dots">{dots}</div>
        <div className="pf-body">
          {top}
          <div className="pf-head">
            <h1 className="fr-ps-title pf-title">{title}</h1>
            {body && <p className="fr-ps-sub pf-sub">{body}</p>}
          </div>
          {middle}
          <div className="fr-ps-actions pf-actions">
            {primary && (
              <Button ref={ref} variant="primary" className="fr-primary fr-ps-go" disabled={primary.disabled} onClick={primary.onClick}>
                {icon && <Icon name={icon} />}
                {primary.label}
                {!icon && <Icon name="arrow-right" />}
              </Button>
            )}
            {actions}
            {back && (
              <Button variant="ghost" className="fr-quiet fr-back pf-back" icon="arrow-left" onClick={back.onClick}>
                {back.label}
              </Button>
            )}
          </div>
        </div>
      </div>
    </>
  );
}
