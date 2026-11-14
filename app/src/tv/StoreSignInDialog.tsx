import "../styles/tv-signin.css";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { TvBrand } from "./logos";
import { t } from "../i18n/t";

type Props = { store: string; brandId: string; onDone: () => void; onClose: () => void };

/** Frame 1t without the QR code and short link (no server yet): the store's 84 px mark, what to do on a computer, and a check. */
export function StoreSignInDialog({ store, brandId, onDone, onClose }: Props) {
  return (
    <Dialog
      title={t("Finish connecting {} on your computer", store)}
      className="tv-signin"
      onClose={onClose}
      actions={
        <>
          <Button
            variant="primary"
            onClick={() => {
              onDone();
              onClose();
            }}
          >
            {t("I've finished")}
          </Button>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
        </>
      }
    >
      <div className="tv-signin-body">
        <TvBrand id={brandId} kind="signIn" label={store} />
        <p>{t("{}'s sign-in needs a browser, and there is none on this screen. Open Moth on your computer, connect {} in Settings, then come back and press I've finished.", store, store)}</p>
      </div>
    </Dialog>
  );
}
