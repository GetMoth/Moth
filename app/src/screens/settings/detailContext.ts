import { createContext, useContext } from "react";

export type DetailTarget = { id: string; title: string };

/** Opens a detail page over the current Settings group: the page shows only that page with a back button. */
export const DetailContext = createContext<(target: DetailTarget) => void>(() => undefined);

export const useOpenDetail = () => useContext(DetailContext);
