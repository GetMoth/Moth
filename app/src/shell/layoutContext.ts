import { createContext, useContext } from "react";
import { layoutFor, type Layout } from "./layout";

export const LayoutContext = createContext<Layout>(layoutFor(1280));

export function useLayout(): Layout {
  return useContext(LayoutContext);
}
