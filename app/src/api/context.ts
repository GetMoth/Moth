import { createContext, useContext } from "react";
import type { MothApi } from "./MothApi";

export const ApiContext = createContext<MothApi | null>(null);

export function useApi(): MothApi {
  const api = useContext(ApiContext);
  if (!api) throw new Error("useApi() must be used inside <ApiContext.Provider>.");
  return api;
}
