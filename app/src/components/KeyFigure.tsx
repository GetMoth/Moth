export type KeyFigureProps = {
  value: string;
  label: string;
  color?: string;
  /** A bar that has focus on a pad: its value and label take the place of the headline until focus leaves. */
  focused?: { value: string; label: string } | null;
};

export function KeyFigure({ value, label, color = "var(--c-violet)", focused }: KeyFigureProps) {
  const shown = focused && focused.value ? focused : { value, label };
  return (
    <div className="m-key-figure" data-following={focused ? "true" : undefined}>
      <span className="m-key-figure-value" style={{ color }}>
        {shown.value}
      </span>
      <span className="m-key-figure-label">{shown.label}</span>
    </div>
  );
}
