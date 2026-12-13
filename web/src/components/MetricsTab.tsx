import {
  Activity,
  Clock,
  Cpu,
  HardDrive,
  MemoryStick,
  Network,
  RefreshCw,
  Users,
} from 'lucide-react';
import { useCallback, useEffect, useState, type KeyboardEvent } from 'react';
import { api, ApiError } from '../api/client';
import type {
  GameServer,
  MetricSample,
  MetricsRange,
  ServerMetricsResponse,
} from '../api/types';
import { formatBytes, formatDuration, formatRate } from '../lib/format';

interface SeriesConfig {
  label: string;
  color: string;
  getValue: (s: MetricSample) => number | null;
}

interface MetricChartProps {
  title: string;
  subtitle: string;
  samples: MetricSample[];
  startSec: number;
  endSec: number;
  resolutionSecs: number;
  series: SeriesConfig[];
  formatValue: (v: number) => string;
  minimumScale: number;
  reference?: number;
  referenceLabel?: string;
  selectedIdx: number | null;
  onSelect: (idx: number | null) => void;
}

function formatAxisTime(unixSec: number, multiDay: boolean): string {
  const d = new Date(unixSec * 1000);
  return d.toLocaleString(undefined, {
    ...(multiDay ? ({ month: 'short', day: 'numeric' } as const) : {}),
    hour: '2-digit',
    minute: '2-digit',
  });
}

function MetricChart({
  title,
  subtitle,
  samples,
  startSec,
  endSec,
  resolutionSecs,
  series,
  formatValue,
  minimumScale,
  reference,
  referenceLabel,
  selectedIdx,
  onSelect,
}: MetricChartProps) {
  const width = 600;
  const height = 160;
  const padTop = 8;
  const padBot = 6;
  const plotH = height - padTop - padBot;

  const allValues: number[] = [];
  if (typeof reference === 'number' && Number.isFinite(reference)) {
    allValues.push(reference);
  }
  const perSeriesValues = series.map((ser) =>
    samples.map((s) => {
      const v = ser.getValue(s);
      if (typeof v === 'number' && Number.isFinite(v) && v >= 0) {
        allValues.push(v);
        return v;
      }
      return null;
    }),
  );

  const maximum = Math.max(minimumScale, ...allValues) * 1.08;
  const span = Math.max(1, endSec - startSec);
  const toX = (ts: number) => Math.max(0, Math.min(width, ((ts - startSec) / span) * width));
  const toY = (v: number) => padTop + plotH - (Math.min(maximum, Math.max(0, v)) / maximum) * plotH;

  const hasData = allValues.length > (typeof reference === 'number' ? 1 : 0);
  const currentIdx = selectedIdx === null ? samples.length - 1 : selectedIdx;
  const currentSample = currentIdx >= 0 ? samples[currentIdx] : undefined;

  function onKeyDown(e: KeyboardEvent<SVGSVGElement>) {
    if (samples.length === 0) return;
    if (e.key === 'Escape') {
      onSelect(null);
      return;
    }
    const next =
      e.key === 'ArrowLeft'
        ? Math.max(0, currentIdx - 1)
        : e.key === 'ArrowRight'
          ? Math.min(samples.length - 1, currentIdx + 1)
          : e.key === 'Home'
            ? 0
            : e.key === 'End'
              ? samples.length - 1
              : null;
    if (next === null) return;
    e.preventDefault();
    onSelect(next);
  }

  return (
    <figure className="ssm-card p-5 space-y-3 min-w-0">
      <figcaption className="flex flex-wrap items-baseline justify-between gap-2">
        <div className="min-w-0">
          <div className="text-sm font-semibold">{title}</div>
          <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>
            {currentSample && selectedIdx !== null
              ? `${formatAxisTime(currentSample.timestamp, endSec - startSec > 86400)}`
              : subtitle}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-3 text-sm font-mono font-semibold tabular-nums">
          {series.map((ser, sIdx) => {
            const v = currentIdx >= 0 ? perSeriesValues[sIdx][currentIdx] : null;
            return (
              <span key={ser.label} className="inline-flex items-center gap-1.5">
                {series.length > 1 && (
                  <span
                    className="h-2 w-2 rounded-full shrink-0"
                    style={{ backgroundColor: ser.color }}
                  />
                )}
                <span style={{ color: series.length > 1 ? ser.color : 'var(--ink)' }}>
                  {series.length > 1 ? `${ser.label}: ` : ''}
                  {v === null ? '—' : formatValue(v)}
                </span>
              </span>
            );
          })}
        </div>
      </figcaption>

      <div className="relative flex h-40 gap-2">
        <div
          aria-hidden="true"
          className="flex w-14 shrink-0 flex-col justify-between pb-1 text-right text-[11px] font-mono tabular-nums"
          style={{ color: 'var(--ink-muted)' }}
        >
          <span>{formatValue(maximum)}</span>
          <span>{formatValue(maximum / 2)}</span>
          <span>{formatValue(0)}</span>
        </div>

        <svg
          viewBox={`0 0 ${width} ${height}`}
          preserveAspectRatio="none"
          className="h-40 min-w-0 flex-1 overflow-visible rounded outline-none cursor-crosshair"
          role="img"
          aria-label={`${title} metrics chart`}
          tabIndex={hasData ? 0 : undefined}
          onKeyDown={onKeyDown}
          onBlur={() => onSelect(null)}
          onPointerLeave={() => onSelect(null)}
          onPointerMove={(e) => {
            if (samples.length === 0) return;
            const rect = e.currentTarget.getBoundingClientRect();
            const targetTs = startSec + ((e.clientX - rect.left) / Math.max(1, rect.width)) * span;
            let best = 0;
            let bestDist = Math.abs(samples[0].timestamp - targetTs);
            for (let i = 1; i < samples.length; i += 1) {
              const d = Math.abs(samples[i].timestamp - targetTs);
              if (d < bestDist) {
                bestDist = d;
                best = i;
              }
            }
            onSelect(best);
          }}
        >
          {[padTop, padTop + plotH / 2, padTop + plotH].map((yPos) => (
            <line
              key={yPos}
              x1="0"
              x2={width}
              y1={yPos}
              y2={yPos}
              stroke="var(--border)"
              vectorEffect="non-scaling-stroke"
            />
          ))}

          {typeof reference === 'number' && Number.isFinite(reference) && (
            <line
              x1="0"
              x2={width}
              y1={toY(reference)}
              y2={toY(reference)}
              stroke="var(--ink-muted)"
              strokeDasharray="4 4"
              strokeOpacity="0.65"
              vectorEffect="non-scaling-stroke"
            />
          )}

          {series.map((ser, sIdx) => {
            const vals = perSeriesValues[sIdx];
            let linePath = '';
            const areaPaths: string[] = [];
            let segStartX = 0;
            let lastX = 0;
            let segPoints = '';
            let connected = false;

            const flushArea = () => {
              if (connected && segPoints && sIdx === 0 && series.length === 1) {
                const base = (padTop + plotH).toFixed(2);
                areaPaths.push(`${segPoints} L${lastX.toFixed(2)},${base} L${segStartX.toFixed(2)},${base} Z`);
              }
              segPoints = '';
            };

            samples.forEach((sample, idx) => {
              const v = vals[idx];
              if (v === null) {
                flushArea();
                connected = false;
                return;
              }
              const gap = idx > 0 && sample.timestamp - samples[idx - 1].timestamp > resolutionSecs * 3;
              if (gap) {
                flushArea();
                connected = false;
              }
              const px = toX(sample.timestamp);
              const py = toY(v);
              if (!connected) {
                segStartX = px;
                segPoints = `M${px.toFixed(2)},${py.toFixed(2)}`;
                linePath += `M${px.toFixed(2)},${py.toFixed(2)} `;
              } else {
                segPoints += ` L${px.toFixed(2)},${py.toFixed(2)}`;
                linePath += `L${px.toFixed(2)},${py.toFixed(2)} `;
              }
              lastX = px;
              connected = true;
            });
            flushArea();

            return (
              <g key={ser.label}>
                {areaPaths.map((d, aIdx) => (
                  <path key={aIdx} d={d} fill={ser.color} fillOpacity="0.12" />
                ))}
                {linePath && (
                  <path
                    d={linePath}
                    fill="none"
                    stroke={ser.color}
                    strokeWidth="2"
                    strokeLinejoin="round"
                    vectorEffect="non-scaling-stroke"
                  />
                )}
                {samples.length === 1 && vals[0] !== null && (
                  <circle cx={toX(samples[0].timestamp)} cy={toY(vals[0])} r="3.5" fill={ser.color} />
                )}
              </g>
            );
          })}

          {selectedIdx !== null && currentSample && (
            <g>
              <line
                x1={toX(currentSample.timestamp)}
                x2={toX(currentSample.timestamp)}
                y1="0"
                y2={height}
                stroke="var(--ink-muted)"
                strokeDasharray="3 3"
                vectorEffect="non-scaling-stroke"
              />
              {series.map((ser, sIdx) => {
                const v = perSeriesValues[sIdx][currentIdx];
                if (v === null) return null;
                return (
                  <circle
                    key={ser.label}
                    cx={toX(currentSample.timestamp)}
                    cy={toY(v)}
                    r="3.5"
                    fill={ser.color}
                    stroke="var(--surface)"
                    strokeWidth="1.5"
                  />
                );
              })}
            </g>
          )}
        </svg>

        {!hasData && (
          <div
            className="pointer-events-none absolute inset-0 flex items-center justify-center pl-14 text-xs"
            style={{ color: 'var(--ink-muted)' }}
          >
            {samples.length === 0 ? 'Collecting metrics...' : 'Server offline during this window'}
          </div>
        )}
      </div>

      <div
        aria-hidden="true"
        className="flex items-center justify-between pl-16 text-[11px] font-mono tabular-nums"
        style={{ color: 'var(--ink-muted)' }}
      >
        <span>{formatAxisTime(startSec, endSec - startSec > 86400)}</span>
        {referenceLabel && <span>{referenceLabel}</span>}
        <span>{formatAxisTime(endSec, endSec - startSec > 86400)}</span>
      </div>
    </figure>
  );
}

const RANGES: { id: MetricsRange; label: string }[] = [
  { id: '15m', label: '15m' },
  { id: '1h', label: '1h' },
  { id: '6h', label: '6h' },
  { id: '24h', label: '24h' },
  { id: '7d', label: '7d' },
];

export function MetricsTab({ server }: { server: GameServer }) {
  const [range, setRange] = useState<MetricsRange>('1h');
  const [data, setData] = useState<ServerMetricsResponse | null>(null);
  const [selectedIdx, setSelectedIdx] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [sampling, setSampling] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const res = await api.serverMetrics(server.id, range);
      setData(res);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load server metrics');
    } finally {
      setLoading(false);
    }
  }, [server.id, range]);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 10_000);
    return () => window.clearInterval(timer);
  }, [load]);

  async function sampleNow() {
    setSampling(true);
    try {
      await api.sampleMetricsNow(server.id);
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to collect metrics sample');
    } finally {
      setSampling(false);
    }
  }

  if (loading && !data) {
    return (
      <div className="ssm-card p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
        Loading server metrics...
      </div>
    );
  }

  const cur = data?.current;
  const sum = data?.summary;
  const samples = data?.samples ?? [];
  const memLimitBytes = cur?.memory_limit_bytes || server.memory_mb * 1024 * 1024;

  return (
    <div className="space-y-5">
      <div className="ssm-card p-5 flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <Activity className="h-4 w-4" style={{ color: 'var(--accent)' }} />
            <h3 className="font-semibold text-base">Server Metrics &amp; Telemetry</h3>
          </div>
          <p className="text-xs mt-1" style={{ color: 'var(--ink-muted)' }}>
            Sampled automatically every {data?.sample_interval_seconds ?? 30}s and retained for 7 days
            {sum ? ` (${sum.sample_count} points in window).` : '.'}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div
            className="inline-flex p-0.5 rounded-lg border"
            style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
            role="group"
            aria-label="Metrics time range"
          >
            {RANGES.map((r) => {
              const active = range === r.id;
              return (
                <button
                  key={r.id}
                  type="button"
                  onClick={() => {
                    setRange(r.id);
                    setSelectedIdx(null);
                  }}
                  className="px-2.5 py-1 rounded-md text-xs font-medium cursor-pointer transition-colors"
                  style={{
                    backgroundColor: active ? 'var(--surface)' : 'transparent',
                    color: active ? 'var(--accent)' : 'var(--ink-muted)',
                  }}
                >
                  {r.label}
                </button>
              );
            })}
          </div>

          <button
            type="button"
            className="ssm-btn-secondary text-xs"
            disabled={sampling}
            onClick={() => void sampleNow()}
          >
            <RefreshCw className={`h-3.5 w-3.5 ${sampling ? 'animate-spin' : ''}`} />
            {sampling ? 'Sampling...' : 'Sample Now'}
          </button>
        </div>
      </div>

      {error && (
        <p role="alert" className="ssm-alert">
          {error}
        </p>
      )}

      {cur && sum && (
        <div className="grid grid-cols-2 lg:grid-cols-6 gap-3">
          <div className="ssm-card p-4">
            <div className="flex items-center gap-1.5 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <Clock className="h-3.5 w-3.5" style={{ color: 'var(--ok)' }} />
              Uptime ({range})
            </div>
            <div className="font-mono font-semibold text-base mt-1">
              {cur.online ? formatDuration(cur.uptime_seconds) : 'Offline'}
            </div>
            <div className="text-[11px] font-mono mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              {sum.uptime_percent.toFixed(1)}% availability
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-1.5 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <Cpu className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              CPU Load
            </div>
            <div className="font-mono font-semibold text-base mt-1">
              {cur.online ? `${cur.cpu_percent.toFixed(1)}%` : '—'}
            </div>
            <div className="text-[11px] font-mono mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              Avg {sum.avg_cpu.toFixed(1)}% · Peak {sum.peak_cpu.toFixed(1)}%
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-1.5 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <MemoryStick className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Memory
            </div>
            <div className="font-mono font-semibold text-base mt-1">
              {cur.online ? formatBytes(cur.memory_bytes) : '—'}
            </div>
            <div className="text-[11px] font-mono mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              of {formatBytes(memLimitBytes)} · Peak {formatBytes(sum.peak_memory_bytes)}
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-1.5 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <Users className="h-3.5 w-3.5" style={{ color: 'var(--ok)' }} />
              Players
            </div>
            <div className="font-mono font-semibold text-base mt-1">
              {cur.online && cur.players !== null
                ? `${cur.players}${cur.max_players ? ` / ${cur.max_players}` : ''}`
                : '—'}
            </div>
            <div className="text-[11px] font-mono mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              Peak {sum.peak_players} in {range}
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-1.5 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <Network className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Network Rate
            </div>
            <div className="font-mono font-semibold text-base mt-1 truncate">
              {cur.online ? `↓ ${formatRate(cur.net_rx_rate)}` : '—'}
            </div>
            <div className="text-[11px] font-mono mt-0.5 truncate" style={{ color: 'var(--ink-muted)' }}>
              {cur.online ? `↑ ${formatRate(cur.net_tx_rate)} · ${cur.pids} threads` : 'Offline'}
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-1.5 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <HardDrive className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Disk Footprint
            </div>
            <div className="font-mono font-semibold text-base mt-1">
              {formatBytes(cur.disk_bytes)}
            </div>
            <div className="text-[11px] font-mono mt-0.5 truncate" style={{ color: 'var(--ink-muted)' }}>
              {cur.online
                ? `R ${formatBytes(cur.block_read_bytes)} · W ${formatBytes(cur.block_write_bytes)}`
                : 'World & game files'}
            </div>
          </div>
        </div>
      )}

      {data && (
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <MetricChart
            title="CPU Usage"
            subtitle={`Container CPU across ${cur?.cpu_cores ?? 1} host cores`}
            samples={samples}
            startSec={data.start}
            endSec={data.end}
            resolutionSecs={data.resolution_seconds}
            series={[
              {
                label: 'CPU',
                color: 'var(--accent)',
                getValue: (s) => s.cpu_percent,
              },
            ]}
            formatValue={(v) => `${v.toFixed(1)}%`}
            minimumScale={25}
            selectedIdx={selectedIdx}
            onSelect={setSelectedIdx}
          />

          <MetricChart
            title="Memory Usage"
            subtitle={`Container RAM limit: ${formatBytes(memLimitBytes)}`}
            samples={samples}
            startSec={data.start}
            endSec={data.end}
            resolutionSecs={data.resolution_seconds}
            series={[
              {
                label: 'Memory',
                color: 'var(--accent)',
                getValue: (s) => s.memory_bytes,
              },
            ]}
            formatValue={formatBytes}
            minimumScale={Math.max(256 * 1024 * 1024, memLimitBytes)}
            reference={memLimitBytes}
            referenceLabel={`Limit ${formatBytes(memLimitBytes)}`}
            selectedIdx={selectedIdx}
            onSelect={setSelectedIdx}
          />

          <MetricChart
            title="Online Players"
            subtitle={cur?.max_players ? `Configured cap: ${cur.max_players} players` : 'Live RCON player count'}
            samples={samples}
            startSec={data.start}
            endSec={data.end}
            resolutionSecs={data.resolution_seconds}
            series={[
              {
                label: 'Players',
                color: 'var(--ok)',
                getValue: (s) => s.players,
              },
            ]}
            formatValue={(v) => `${Math.round(v)}`}
            minimumScale={Math.max(4, cur?.max_players ?? 10)}
            reference={cur?.max_players ?? undefined}
            referenceLabel={cur?.max_players ? `Cap ${cur.max_players}` : undefined}
            selectedIdx={selectedIdx}
            onSelect={setSelectedIdx}
          />

          <MetricChart
            title="Network Throughput"
            subtitle={`Avg ↓ ${formatRate(sum?.avg_net_rx_rate ?? 0)} · ↑ ${formatRate(sum?.avg_net_tx_rate ?? 0)}`}
            samples={samples}
            startSec={data.start}
            endSec={data.end}
            resolutionSecs={data.resolution_seconds}
            series={[
              {
                label: 'In',
                color: 'var(--accent)',
                getValue: (s) => s.net_rx_rate,
              },
              {
                label: 'Out',
                color: 'var(--warn)',
                getValue: (s) => s.net_tx_rate,
              },
            ]}
            formatValue={formatRate}
            minimumScale={1024}
            selectedIdx={selectedIdx}
            onSelect={setSelectedIdx}
          />
        </div>
      )}
    </div>
  );
}
