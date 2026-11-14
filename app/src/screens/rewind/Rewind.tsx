import { useShell } from "../../shell/context";
import { Deferred } from "../../shell/Deferred";
import { lazyNamed } from "../../shell/lazyLoad";

const RewindLayer = lazyNamed(() => import("./RewindLayer"), "RewindLayer");

/** The full-screen Rewind layer (z 85), open while the shell holds a scope. Its code loads on first use. */
export function Rewind({ onSupport }: { onSupport: () => void }) {
  const { rewindScope } = useShell();
  return rewindScope ? (
    <Deferred>
      <RewindLayer key={JSON.stringify(rewindScope)} scope={rewindScope} onSupport={onSupport} />
    </Deferred>
  ) : null;
}
