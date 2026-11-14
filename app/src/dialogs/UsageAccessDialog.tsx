import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { t } from "../i18n/t";

const usageAccessCopy = () => ({
  title: t("Let Moth see which game is open"),
  why: t("Android keeps app use behind one switch. With it on, Moth can tell when a game you paired is in front of you and count the time."),
  keeps: [t("Which paired games were open, and for how long."), t("Nothing about any other app. Moth never reads them."), t("Nothing leaves this phone except the play time you sync to your own devices.")],
  next: t("Moth opens Android's Usage access list. Find Moth, switch it on, then come back."),
});

/** The explainer before Android's own Usage access screen (v22 frame 09). */
export function UsageAccessDialog({ onOpen, onLater }: { onOpen: () => void; onLater: () => void }) {
  const c = usageAccessCopy();
  return (
    <Dialog
      title={c.title}
      onClose={onLater}
      className="np-dialog"
      top={
        <span className="np-icon">
          <Icon name="device-mobile" />
        </span>
      }
      actions={
        <>
          <Button variant="ghost" onClick={onLater}>
            {t("Not now")}
          </Button>
          <Button variant="primary" onClick={onOpen}>
            {t("Open settings")}
          </Button>
        </>
      }
    >
      <div className="np-body">
        <section>
          <h3 className="np-head">{t("Why")}</h3>
          <p>{c.why}</p>
        </section>
        <section>
          <h3 className="np-head">{t("What Moth keeps")}</h3>
          <ul>
            {c.keeps.map((k) => (
              <li key={k}>
                <Icon name="check" />
                {k}
              </li>
            ))}
          </ul>
        </section>
        <section>
          <h3 className="np-head">{t("Next")}</h3>
          <p>{c.next}</p>
        </section>
      </div>
    </Dialog>
  );
}
