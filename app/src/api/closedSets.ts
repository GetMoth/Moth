import type { AskKind } from "../bindings/AskKind";
import type { DisconnectStore } from "../bindings/DisconnectStore";
import type { SyncScope } from "../bindings/SyncScope";

const SYNC_SCOPES: Record<SyncScope, true> = { all: true, steam: true, gog: true, epic: true, itch: true, xbox: true, local: true, hoyoverse: true };
const DISCONNECTABLE: Record<DisconnectStore, true> = { steam: true, gog: true, epic: true, itch: true, xbox: true };

/** A Settings row's id as a sync scope, or null when that row has no sync. */
export const asSyncScope = (id: string): SyncScope | null => (Object.hasOwn(SYNC_SCOPES, id) ? (id as SyncScope) : null);

/** A Settings row's id as a store whose login can be removed, or null. */
export const asDisconnectStore = (id: string): DisconnectStore | null => (Object.hasOwn(DISCONNECTABLE, id) ? (id as DisconnectStore) : null);

export type { AskKind, DisconnectStore, SyncScope };
