export type ServerState = 'running' | 'busy' | 'stopped' | 'failed';

/** State is carried by the text label as well as the tint, never by color alone. */
export function StatusPill({ state, label }: { state: ServerState; label: string }) {
  return (
    <span className="ssm-status shrink-0" data-state={state}>
      {label}
    </span>
  );
}

/** Usage meter with an accessible value; turns amber at 75% and red at 90%. */
export function UsageMeter({ used, total, label }: { used: number; total: number; label: string }) {
  const pct = total > 0 ? Math.max(0, Math.min(100, (used / total) * 100)) : 0;
  const level = pct >= 90 ? 'critical' : pct >= 75 ? 'high' : 'normal';
  return (
    <div
      className="ssm-meter mt-2.5"
      data-level={level}
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(pct)}
    >
      <span style={{ width: `${pct}%` }} />
    </div>
  );
}
