import { SideSheet } from "../components/SideSheet";
import { NeedsDecision } from "../screens/settings/NeedsDecision";
import { useLayer } from "./context";

/** Needs you opens this for a decision about two different games, which has no one game card to sit on. */
export function DecisionSheet({ label, onClose }: { label: string; onClose: () => void }) {
  useLayer("sheet", true, onClose);
  return (
    <SideSheet label={label} onClose={onClose}>
      <NeedsDecision />
    </SideSheet>
  );
}
