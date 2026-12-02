import { lazyNamed } from "./lazyLoad";

export const NeedsDecision = lazyNamed(() => import("../screens/settings/NeedsDecision"), "NeedsDecision");
