import { SideSheet } from "../components/SideSheet";
import { useLayer } from "./context";
import { Deferred } from "./Deferred";
import { NeedsDecision } from "./decisionParts";

/** Needs you opens this for a decision about two different games, which has no one game card to sit on. */
export function DecisionSheet({ label, onClose }: { label: string; onClose: () => void }) {
  useLayer("sheet", true, onClose);
  return (
    <Deferred>
      <SideSheet label={label} onClose={onClose}>
        <NeedsDecision />
      </SideSheet>
    </Deferred>
  );
}
