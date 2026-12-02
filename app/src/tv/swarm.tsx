import { MothSwarm } from "../fx/MothSwarm";

import { TV_SWARM, TV_SWARM_RECORDING } from "./swarmSpec";

/** The moths round a TV screen's one lit element; only a recording cover lets frost draw over it. `MothSwarm` already draws nothing under reduced motion or on battery. */
export function TvSwarm({ recording = false, steam = false }: { recording?: boolean; steam?: boolean }) {
  return <MothSwarm {...(recording ? TV_SWARM_RECORDING : TV_SWARM)} behind over={recording} steam={steam && recording} />;
}
