import { AlertCircle, CheckCircle2, Loader2 } from 'lucide-react';
import type { TaskProgress } from '../api/types';
import { formatBytes } from '../lib/format';

export function ProgressBanner({ progress }: { progress: TaskProgress | null }) {
  if (!progress) return null;
  const isFailed = progress.stage === 'failed';
  const isDone = !progress.active && progress.stage === 'completed';
  const pct = Math.max(0, Math.min(100, Math.round(progress.percent)));

  const showBytes =
    progress.total > 1024 && (progress.operation === 'install' || progress.operation === 'download');

  return (
    <div
      role="status"
      aria-live="polite"
      className="ssm-card p-4 space-y-2.5"
      style={{
        borderColor: isFailed ? 'var(--danger)' : isDone ? 'var(--ok)' : 'var(--accent)',
      }}
    >
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 min-w-0">
          {isFailed ? (
            <AlertCircle className="h-4 w-4 shrink-0" style={{ color: 'var(--danger)' }} />
          ) : isDone ? (
            <CheckCircle2 className="h-4 w-4 shrink-0" style={{ color: 'var(--ok)' }} />
          ) : (
            <Loader2 className="h-4 w-4 shrink-0 animate-spin" style={{ color: 'var(--accent)' }} />
          )}
          <span className={`text-sm font-semibold ${isFailed ? 'break-words' : 'truncate'}`}>
            {progress.message}
          </span>
        </div>
        <div className="flex items-center gap-2 shrink-0 text-xs font-mono" style={{ color: 'var(--ink-muted)' }}>
          {showBytes && (
            <span>
              {formatBytes(progress.current)} / {formatBytes(progress.total)}
            </span>
          )}
          {!isFailed && <span className="font-semibold">{pct}%</span>}
        </div>
      </div>

      {!isFailed && (
        <div
          className="h-2 w-full rounded-full overflow-hidden"
          style={{ backgroundColor: 'var(--surface-subtle)' }}
          role="progressbar"
          aria-label={progress.message}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={pct}
        >
          <div
            className="h-full rounded-full transition-all duration-300"
            style={{
              width: `${progress.active && pct < 3 ? 6 : pct}%`,
              backgroundColor: isDone ? 'var(--ok)' : 'var(--accent)',
            }}
          />
        </div>
      )}
    </div>
  );
}
