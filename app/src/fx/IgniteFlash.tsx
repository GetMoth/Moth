import "../styles/fx.css";
export function IgniteFlash({ x, y }: { x: number; y: number }) {
  return <div aria-hidden="true" className="fx-ignite" style={{ left: x, top: y }} />;
}
