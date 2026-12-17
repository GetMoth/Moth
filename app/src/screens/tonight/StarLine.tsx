import "../../styles/tonight.css";
import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { StarFlow } from "../../bindings/StarFlow";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { t, tp } from "../../i18n/t";
import { useStops } from "../../pad/useStops";
import { messageOf } from "../../shell/useUndoable";
import { Qr } from "../pairing/PairParts";

type Shown = StarFlow["state"] | "ask";

const POLL_MS = 2000;
const REPO_URL = "https://github.com/GetMoth/Moth";

const ICON: Record<Shown, string> = { ask: "star", idle: "star", waiting: "star", done: "check-circle", expired: "clock-countdown", denied: "x-circle", refused: "warning-circle", offline: "wifi-slash" };

/** The star flow as one quiet line: the ask, the code while GitHub waits, then thanks or a way back. `onGone` runs when it should disappear. */
export function StarCard({ start = "ask", onGone, onNotNow }: { start?: "ask" | "now"; onGone: () => void; onNotNow?: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { tv } = useStops();
  const [flow, setFlow] = useState<StarFlow | null>(null);
  const shown: Shown = flow && flow.state !== "idle" ? flow.state : "ask";

  const begin = () => void api.starStart(!tv).then(setFlow, (e: unknown) => toast(messageOf(e)));

  useEffect(() => {
    if (start === "now") begin();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs once when the About row opens the card
  }, []);

  useEffect(() => {
    if (flow?.state !== "waiting") return;
    const id = setInterval(() => {
      void api.starStatus().then((next) => next.state !== "waiting" && next.state !== "idle" && setFlow(next), () => undefined);
    }, POLL_MS);
    return () => clearInterval(id);
  }, [api, flow?.state]);

  const cancel = () => {
    void api.starCancel().catch(() => undefined);
    if (start === "now") onGone();
    else setFlow(null);
  };
  const notNow = () => {
    if (onNotNow) onNotNow();
    onGone();
  };
  const copy = async (code: string) => {
    try {
      await navigator.clipboard.writeText(code);
      toast(t("Copied"));
    } catch {
      return;
    }
  };

  return (
    <section className="tn-star" data-state={shown} aria-label={t("Star Moth on GitHub")}>
      <span className="tn-star-icon" aria-hidden="true">
        <Icon name={ICON[shown]} size={18} fill={shown === "ask" || shown === "waiting"} />
      </span>
      {shown === "ask" && (
        <>
          <p>
            <b>{t("Moth is free and open source.")}</b> {t("A star on GitHub helps other players find it. You need a GitHub account. Moth can only add the star.")}
          </p>
          <div className="tn-star-acts">
            <Button size="sm" variant="secondary" icon="github-logo" onClick={begin}>
              {t("Star Moth on GitHub")}
            </Button>
            <Button size="sm" variant="ghost" onClick={notNow}>
              {t("Not now")}
            </Button>
          </div>
        </>
      )}
      {flow?.state === "waiting" && (
        <div className="tn-star-flow" aria-live="polite">
          <p>
            <b>{t("Enter this code on GitHub and approve Moth.")}</b> {t("Moth can only add the star.")}
          </p>
          <p className="tn-star-sub">{withUrl(tv ? t("Scan with your phone, or go to {}.", URL_SLOT) : t("Moth opened {} in your browser.", URL_SLOT), hostPath(flow.verification_uri))}</p>
          <div className="tn-star-code">
            {tv && <Qr text={flow.verification_uri} size={180} label={t("QR code to open GitHub")} />}
            <div className="tn-star-codecol">
              <div className="tn-star-coderow">
                <code dir="ltr">{flow.user_code}</code>
                {!tv && (
                  <Button size="sm" variant="ghost" icon="copy" onClick={() => void copy(flow.user_code)}>
                    {t("Copy")}
                  </Button>
                )}
              </div>
              <span className="tn-star-sub">{tp(minutes(flow.expires_in), "Works for {} minute", "Works for {} minutes")}</span>
              <span className="tn-star-wait" role="status">
                <span className="tn-star-spin" aria-hidden="true" />
                {t("Waiting for GitHub…")}
              </span>
            </div>
          </div>
          <div className="tn-star-acts">
            {!tv && (
              <Button size="sm" variant="ghost" icon="arrow-square-out" onClick={() => void api.openLink(flow.verification_uri).catch((e: unknown) => toast(messageOf(e)))}>
                {t("Open GitHub again")}
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={cancel}>
              {t("Cancel")}
            </Button>
          </div>
        </div>
      )}
      {shown === "done" && (
        <>
          <p>
            <b>{t("Thank you for the star!")}</b> {t("Moth didn't save your GitHub sign-in.")}
          </p>
          <div className="tn-star-acts">
            <Button size="sm" variant="ghost" onClick={onGone}>
              {t("Close")}
            </Button>
          </div>
        </>
      )}
      {shown === "refused" && (
        <>
          <p>
            <b>{t("GitHub didn't let Moth add the star.")}</b> {withUrl(t("You can star Moth at {} instead.", URL_SLOT), hostPath(REPO_URL))}
          </p>
          <div className="tn-star-acts">
            {!tv && (
              <Button size="sm" variant="secondary" icon="arrow-square-out" onClick={() => void api.openLink(REPO_URL).catch((e: unknown) => toast(messageOf(e)))}>
                {t("Open GitHub")}
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={notNow}>
              {t("Not now")}
            </Button>
          </div>
        </>
      )}
      {(shown === "expired" || shown === "denied" || shown === "offline") && (
        <>
          <p>
            <b>{shown === "expired" ? t("The code expired.") : shown === "denied" ? t("Moth wasn't approved on GitHub.") : t("Moth can't reach GitHub right now.")}</b>
            {shown === "expired" && <> {t("You can get a new one.")}</>}
            {shown === "denied" && <> {t("Nothing was starred.")}</>}
          </p>
          <div className="tn-star-acts">
            <Button size="sm" variant="secondary" onClick={begin}>
              {shown === "expired" ? t("Get a new code") : t("Try again")}
            </Button>
            <Button size="sm" variant="ghost" onClick={notNow}>
              {t("Not now")}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}

const URL_SLOT = "\u2060URL\u2060";

/** The translated sentence with the address set in its own left-to-right code span. */
function withUrl(sentence: string, url: string) {
  const [before, after] = sentence.split(URL_SLOT);
  return (
    <>
      {before}
      <span className="tn-star-url" dir="ltr">
        {url}
      </span>
      {after}
    </>
  );
}

function minutes(seconds: number): number {
  return Math.max(1, Math.round(seconds / 60));
}

function hostPath(uri: string): string {
  return uri.replace(/^https?:\/\//, "");
}

/** Plan's one-time line asking for a GitHub star; hidden until Rust says it is due and a GitHub App is set up. */
export function StarLine() {
  const api = useApi();
  const [shown, setShown] = useState(false);
  useEffect(() => {
    let live = true;
    void api.getStarNudge().then((n) => live && setShown(n.show && n.available), () => undefined);
    return () => {
      live = false;
    };
  }, [api]);
  if (!shown) return null;
  return <StarCard onGone={() => setShown(false)} onNotNow={() => void api.dismissStarNudge().catch(() => undefined)} />;
}
