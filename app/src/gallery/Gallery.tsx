import { useEffect, useState } from "react";
import { SegmentedControl } from "../components/SegmentedControl";
import { Switch } from "../components/Switch";
import { sections } from "./sections";

type Scale = "1" | "1.12" | "1.25";

export default function Gallery() {
  const [contrast, setContrast] = useState(false);
  const [reduce, setReduce] = useState(false);
  const [scale, setScale] = useState<Scale>("1");

  useEffect(() => {
    const el = document.documentElement;
    if (contrast) el.setAttribute("data-a11y", "hc");
    else el.removeAttribute("data-a11y");
    if (reduce) el.setAttribute("data-motion", "reduce");
    else el.removeAttribute("data-motion");
    el.style.setProperty("--ui-zoom", scale);
    return () => {
      el.removeAttribute("data-a11y");
      el.removeAttribute("data-motion");
      el.style.removeProperty("--ui-zoom");
    };
  }, [contrast, reduce, scale]);

  return (
    <div style={{ maxWidth: 1480, margin: "0 auto", padding: "33.6px clamp(16px,4vw,56px) 120px" }}>
      <header style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: "12px 28px", marginBottom: 32 }}>
        <h1 className="t-page-h1" style={{ marginRight: "auto" }}>Gallery</h1>
        <label style={{ display: "flex", alignItems: "center", gap: 10 }}>
          High contrast <Switch label="High contrast" checked={contrast} onChange={setContrast} />
        </label>
        <label style={{ display: "flex", alignItems: "center", gap: 10 }}>
          Reduce motion <Switch label="Reduce motion" checked={reduce} onChange={setReduce} />
        </label>
        <SegmentedControl<Scale> label="Text size" value={scale} onChange={setScale} options={[{ value: "1", label: "Normal" }, { value: "1.12", label: "Large" }, { value: "1.25", label: "Larger" }]} />
      </header>
      <nav aria-label="Gallery sections" style={{ display: "flex", flexWrap: "wrap", gap: "6px 18px", marginBottom: 48 }}>
        {sections.map((s) => (
          <a key={s.id} href={`#${s.id}`}>{s.title}</a>
        ))}
      </nav>
      <div style={{ display: "flex", flexDirection: "column", gap: 64 }}>
        {sections.map((s) => (
          <section key={s.id} id={s.id} aria-labelledby={`${s.id}-h`} style={{ display: "flex", flexDirection: "column", gap: 24, borderTop: "1px solid var(--c-divider)", paddingTop: 24 }}>
            <h2 id={`${s.id}-h`} className="t-section-h2">{s.title}</h2>
            {s.render()}
          </section>
        ))}
      </div>
    </div>
  );
}
