import "../styles/card.css";
import { useLayer, useShell } from "../shell/context";
import { Deferred } from "../shell/Deferred";
import { lazyNamed } from "../shell/lazyLoad";

const AddDialog = lazyNamed(() => import("./AddDialog"), "AddDialog");
const CoverSearchDialog = lazyNamed(() => import("./CoverSearchDialog"), "CoverSearchDialog");
const LogDialog = lazyNamed(() => import("./LogDialog"), "LogDialog");
const SendReportDialog = lazyNamed(() => import("./SendReportDialog"), "SendReportDialog");
const SentReportDialog = lazyNamed(() => import("./SentReportDialog"), "SentReportDialog");
const ShortcutsDialog = lazyNamed(() => import("./ShortcutsDialog"), "ShortcutsDialog");
const StartDialog = lazyNamed(() => import("./StartDialog"), "StartDialog");
const HowItStartsDialog = lazyNamed(() => import("./HowItStartsDialog"), "HowItStartsDialog");
const UmuDialog = lazyNamed(() => import("./UmuDialog"), "UmuDialog");
const WontStartDialog = lazyNamed(() => import("./WontStartDialog"), "WontStartDialog");
const WindowsSupportDialog = lazyNamed(() => import("./UmuDialog"), "WindowsSupportDialog");
const RemotePlayDialog = lazyNamed(() => import("./RemotePlayDialog"), "RemotePlayDialog");
const PlaceHoursDialog = lazyNamed(() => import("./PlaceHoursDialog"), "PlaceHoursDialog");
const SameGameDialog = lazyNamed(() => import("./SameGameDialog"), "SameGameDialog");
const ComingUpDialog = lazyNamed(() => import("./ComingUpDialog"), "ComingUpDialog");
const SwapDialog = lazyNamed(() => import("./SwapDialog"), "SwapDialog");
const RememberChoiceDialog = lazyNamed(() => import("./RememberChoiceDialog"), "RememberChoiceDialog");
const UnmatchedDialog = lazyNamed(() => import("./UnmatchedDialog"), "UnmatchedDialog");

function Open({ dialog, close }: { dialog: NonNullable<ReturnType<typeof useShell>["dialog"]>; close: () => void }) {
  if (dialog.kind === "coming") return <ComingUpDialog onClose={close} />;
  if (dialog.kind === "swap") return <SwapDialog onClose={close} />;
  if (dialog.kind === "place") return <PlaceHoursDialog group={dialog.group} onClose={close} />;
  if (dialog.kind === "unmatched") return <UnmatchedDialog key={dialog.id} id={dialog.id} onClose={close} />;
  if (dialog.kind === "remember") return <RememberChoiceDialog id={dialog.id} option={dialog.option} onClose={close} />;
  if (dialog.kind === "same") return <SameGameDialog appid={dialog.appid} onClose={close} />;
  if (dialog.kind === "art") return <CoverSearchDialog appid={dialog.appid} onClose={close} />;
  if (dialog.kind === "log") return <LogDialog appid={dialog.appid} timer={dialog.timer} onClose={close} />;
  if (dialog.kind === "send-report") return <SendReportDialog problem={dialog.problem} onClose={close} />;
  if (dialog.kind === "sent-report") return <SentReportDialog id={dialog.id} onClose={close} />;
  if (dialog.kind === "umu") return <UmuDialog help={dialog.help} onClose={close} />;
  if (dialog.kind === "wontstart") return <WontStartDialog failure={dialog.failure} onClose={close} />;
  if (dialog.kind === "winsupport") return <WindowsSupportDialog onClose={close} />;
  if (dialog.kind === "remoteplay") return <RemotePlayDialog id={dialog.id} onClose={close} />;
  if (dialog.kind === "shortcuts") return <ShortcutsDialog onClose={close} />;
  if (dialog.kind === "how") return <HowItStartsDialog appid={dialog.appid} name={dialog.name} onClose={close} />;
  if (dialog.kind === "start") return <StartDialog appid={dialog.appid} name={dialog.name} file={dialog.file} folder={dialog.folder} onClose={close} />;
  return <AddDialog query={dialog.query} onClose={close} />;
}

export function Dialogs() {
  const { dialog, closeDialog } = useShell();
  useLayer(dialog?.kind ?? "log", dialog !== null, closeDialog);
  if (!dialog) return null;
  return (
    <Deferred>
      <Open dialog={dialog} close={closeDialog} />
    </Deferred>
  );
}
