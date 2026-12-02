import { useMemo, useState } from "react";
import type { ShareBody } from "../../../bindings/ShareBody";
import type { Look, Shape } from "./theme";

export function useShareOptions(body: ShareBody) {
  const [look, setLook] = useState<Look>("dusk");
  const [shape, setShape] = useState<Shape>("story");
  const [leadKey, setLeadKey] = useState(body.default_lead);
  const [showName, setShowName] = useState(true);
  const lead = useMemo(() => body.leads.find((l) => l.key === leadKey) ?? body.leads[0], [body.leads, leadKey]);
  const mosaic = useMemo(() => (body.covers_allowed ? body.mosaic : []), [body.covers_allowed, body.mosaic]);
  return { look, setLook, shape, setShape, lead, setLeadKey, showName, setShowName, mosaic };
}
