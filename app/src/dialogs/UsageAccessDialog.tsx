import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { t } from "../i18n/t";

const usageAccessCopy = () => ({
  title: t("Let Moth see which game is open"),
  why: t("With this on, Moth counts time while a linked game is open."),
  keeps: [t("Which linked games were open, and for how long."), t("Other apps are never read."), t("Nothing leaves this phone except play time synced to your own devices.")],
  next: t("Find Moth in Android's Usage access list and switch it on."),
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
