import { useMemo, useState } from "react";
import type { ShareBody } from "../../../bindings/ShareBody";
import type { Look, Shape } from "./theme";

export function useShareOptions(body: ShareBody) {
  const [look, setLook] = useState<Look>("dusk");
  const [shape, setShape] = useState<Shape>("story");
  const [leadKey, setLeadKey] = useState(body.default_lead);
  const [showName, setShowName] = useState(true);
  const lead = useMemo(() => body.leads.find((l) => l.key === leadKey) ?? body.leads[0], [body.leads, leadKey]);
  const { mosaic, marks } = useMemo(() => {
    const covers = body.covers_allowed ? body.mosaic : [];
    const done = covers.filter((c) => body.finished.includes(c.appid));
    return { mosaic: [...done, ...covers.filter((c) => !done.includes(c))], marks: done.map((_, i) => i) };
  }, [body.covers_allowed, body.mosaic, body.finished]);
  return { look, setLook, shape, setShape, lead, setLeadKey, showName, setShowName, mosaic, marks };
}
