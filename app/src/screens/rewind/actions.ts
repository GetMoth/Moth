import { createContext, useContext } from "react";

/** A chapter with a list of its own claims Up and Down and Select (the Titles list on a TV). move returns false at an end. */
export type ListNav = { move: (d: 1 | -1) => boolean; select: () => void };

export type RewindActions = {
  replay: () => void;
  next: () => void;
  support: () => void;
  replayKey: number;
  registerList?: (nav: ListNav | null) => void;
};

export const RewindActionsContext = createContext<RewindActions | null>(null);

export function useRewindActions(): RewindActions {
  const actions = useContext(RewindActionsContext);
  if (!actions) throw new Error("useRewindActions() must be used inside <Rewind>.");
  return actions;
}

/** The same, or null where a chapter renders outside the player. */
export function useOptionalRewindActions(): RewindActions | null {
  return useContext(RewindActionsContext);
}
