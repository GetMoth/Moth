import { useId } from "react";
import { MARK_VIEWBOX, MKP } from "../brand/mark";

export function LogoMark({ size = 24 }: { size?: number }) {
  const id = useId();
  return (
    <svg className="m-logo-mark" width={size} height={size} viewBox={MARK_VIEWBOX} aria-hidden="true">
      <defs>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="933">
          <stop offset="0" style={{ stopColor: "var(--logo-0, #fff1d6)" }} />
          <stop offset=".2" style={{ stopColor: "var(--logo-1, #ffd08c)" }} />
          <stop offset=".58" style={{ stopColor: "var(--logo-2, #ffb347)" }} />
          <stop offset="1" style={{ stopColor: "var(--logo-3, #d9581f)" }} />
        </linearGradient>
      </defs>
      <path d={MKP.head} fill={`url(#${id})`} />
      <path d={MKP.wings} fill={`url(#${id})`} fillRule="evenodd" />
    </svg>
  );
}
