import { useMemo } from "react";
import { useApi } from "../../api";
import type { BulkAction } from "../../bindings/BulkAction";
import type { Mutate } from "./useLibraryData";

export function useLibraryActions(mutate: Mutate, onDone: () => void) {
  const api = useApi();
  return useMemo(
    () => ({
      bulk: async (appids: string[], action: BulkAction) => {
        if (await mutate(() => api.bulkUpdate(appids, action))) onDone();
      },
      upNext: (appid: string, on: boolean) => mutate(() => api.setUpNext(appid, on)),
      createShelf: (name: string) => mutate(() => api.createShelf(name)),
      deleteShelf: (name: string) => mutate(() => api.deleteShelf(name)),
    }),
    [api, mutate, onDone],
  );
}
