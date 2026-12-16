import { useEffect, useRef, type CSSProperties } from "react";
import qrcode from "qrcode-generator";
import type { PairingCopy } from "../../bindings/PairingCopy";
import type { PairingDeviceCard } from "../../bindings/PairingDeviceCard";
import { Button } from "../../components/Button";
import { t } from "../../i18n/t";
import { Icon } from "../../components/Icon";
import { PadGlyph } from "../../pad/glyphs";
import { padKeys } from "../../pad/padActions";
import { usePadAction } from "../../pad/usePadAction";

/** The QR on a cream square (so a dark theme never inverts it). The text is the pairing code plus this device's LAN addresses. */
export function Qr({ text, size, label }: { text: string; size: number; label?: string }) {
  const q = qrcode(0, "M");
  q.addData(text);
  q.make();
  const n = q.getModuleCount();
  let d = "";
  for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) if (q.isDark(r, c)) d += `M${c + 2} ${r + 2}h1v1h-1z`;
  return (
    <div className="pair-qr" style={{ "--qr": `${size}px` } as CSSProperties} role="img" aria-label={label ?? t("QR code to pair")}>
      <svg viewBox={`0 0 ${n + 4} ${n + 4}`} shapeRendering="crispEdges" aria-hidden="true">
        <path d={d} fill="#15131f" />
      </svg>
    </div>
  );
}

export function DeviceCard({ card }: { card: PairingDeviceCard }) {
  return (
    <div className="pair-device">
      <span className="pair-device-icon">
        <Icon name={card.icon} size={26} />
      </span>
      <span className="pair-device-name">{card.name}</span>
      <span className="pair-device-platform">{card.platform}</span>
      {card.tag && <span className="pair-device-tag">{card.tag}</span>}
    </div>
  );
}

const LENGTH = 8;

export function CodeSlots({ value }: { value: string }) {
  const slots = Array.from({ length: LENGTH }, (_, i) => value[i] ?? "");
  return (
    <div className="pair-slots" role="group" aria-label={t("Code")} data-testid="pair-slots">
      {slots.map((c, i) => (
        <span key={i} className="pair-slot" data-filled={c ? "1" : undefined} data-gap={i === 4 ? "1" : undefined}>
          {c}
        </span>
      ))}
    </div>
  );
}

let lastKey = "0";

/** The Deck's way to type a code: every character of the alphabet is a button. A types the focused one, B deletes, Y joins, the right stick moves focus. */
export function Keypad({ copy, value, onChange, onJoin }: { copy: PairingCopy; value: string; onChange: (next: string) => void; onJoin: () => void }) {
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef({ value, onChange });
  useEffect(() => {
    latest.current = { value, onChange };
  });
  const add = (c: string) => value.length < LENGTH && onChange(value + c);
  const del = () => onChange(value.slice(0, -1));
  useEffect(() => {
    const keys = Array.from(root.current?.querySelectorAll<HTMLElement>(".pair-key") ?? []);
    (keys.find((k) => k.textContent === lastKey) ?? keys[0])?.focus({ preventScroll: true });
  }, []);
  usePadAction("pad-y", () => (value.length === LENGTH ? (onJoin(), true) : true), { overLayers: true });
  useEffect(() => {
    const keydown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !padKeys.has(e) || latest.current.value.length === 0) return;
      e.stopPropagation();
      e.preventDefault();
      latest.current.onChange(latest.current.value.slice(0, -1));
    };
    window.addEventListener("keydown", keydown, true);
    return () => window.removeEventListener("keydown", keydown, true);
  }, []);
  return (
    <div className="pair-keypad" ref={root} data-stick-focus="1">
      <CodeSlots value={value} />
      <div className="pair-keys" role="group" aria-label={t("Characters")}>
        {[...copy.keypad_alphabet].map((c) => (
          <button key={c} type="button" className="pair-key" onFocus={() => (lastKey = c)} onClick={() => add(c)}>
            {c}
          </button>
        ))}
      </div>
      <div className="pair-hints">
        <span>
          <PadGlyph button="a" set="deck" /> {copy.hint_type}
        </span>
        <span>
          <PadGlyph button="b" set="deck" /> {copy.hint_delete}
        </span>
        <span>
          <PadGlyph button="y" set="deck" /> {copy.hint_join}
        </span>
        <Button size="sm" variant="ghost" onClick={del} aria-label={copy.hint_delete}>
          {copy.hint_delete}
        </Button>
      </div>
    </div>
  );
}
