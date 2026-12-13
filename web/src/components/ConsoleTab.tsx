import {
  ArrowDownToLine,
  Check,
  Copy,
  Eraser,
  Search,
  Send,
  Terminal,
  X,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer } from '../api/types';
import {
  classifyConsoleLine,
  parseAnsiLine,
  splitSemanticParts,
  stripAnsi,
  type ConsoleLevel,
} from '../lib/consoleFormat';

type LevelFilter = 'all' | 'warn' | 'error';

const LEVEL_STYLES: Record<ConsoleLevel, { badge: string; body: string; rowBg?: string }> = {
  error: {
    badge: '#fb7185',
    body: '#fda4af',
    rowBg: 'rgba(244, 63, 94, 0.08)',
  },
  warn: {
    badge: '#fbbf24',
    body: '#fde68a',
    rowBg: 'rgba(245, 158, 11, 0.06)',
  },
  success: {
    badge: '#34d399',
    body: '#6ee7b7',
    rowBg: 'rgba(16, 185, 129, 0.07)',
  },
  rcon: {
    badge: '#38bdf8',
    body: '#7dd3fc',
    rowBg: 'rgba(56, 189, 248, 0.07)',
  },
  debug: {
    badge: '#a78bfa',
    body: '#cbd5e1',
  },
  info: {
    badge: '#60a5fa',
    body: '#e2e8f0',
  },
};

function ColoredLine({ line }: { line: string }) {
  const { hasAnsi, segments } = parseAnsiLine(line);
  if (hasAnsi) {
    return (
      <span>
        {segments.map((seg, idx) => (
          <span
            key={idx}
            style={{
              color: seg.color ?? '#e2e8f0',
              fontWeight: seg.bold ? 600 : undefined,
              opacity: seg.dim ? 0.65 : undefined,
            }}
          >
            {seg.text}
          </span>
        ))}
      </span>
    );
  }

  const level = classifyConsoleLine(line);
  const style = LEVEL_STYLES[level];
  const parts = splitSemanticParts(line);

  if (!parts.levelTag) {
    return <span style={{ color: style.body }}>{line}</span>;
  }

  return (
    <span>
      {parts.timestamp && (
        <span style={{ color: '#64748b' }}>{parts.timestamp} </span>
      )}
      <span className="font-semibold" style={{ color: style.badge }}>
        {parts.levelTag}
      </span>
      {parts.category && (
        <>
          <span style={{ color: '#64748b' }}> : </span>
          <span className="font-medium" style={{ color: '#38bdf8' }}>
            {parts.category}
          </span>
        </>
      )}
      {parts.meta && (
        <span style={{ color: '#64748b' }}> {parts.meta}</span>
      )}
      {parts.category && <span style={{ color: '#475569' }}> &gt; </span>}
      {!parts.category && <span> </span>}
      <span style={{ color: style.body }}>{parts.body}</span>
    </span>
  );
}

export function ConsoleTab({ server }: { server: GameServer }) {
  const [lines, setLines] = useState<string[]>([]);
  const [command, setCommand] = useState('');
  const [sending, setSending] = useState(false);
  const [rconError, setRconError] = useState<string | null>(null);
  const [levelFilter, setLevelFilter] = useState<LevelFilter>('all');
  const [search, setSearch] = useState('');
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const [cmdHistory, setCmdHistory] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState(-1);
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickBottomRef = useRef(true);

  useEffect(() => {
    let mounted = true;
    setLines([]);
    void api.consoleTail(server.id).then((tail) => {
      if (mounted) setLines(tail);
    });
    const unsub = api.subscribeConsoleStream(server.id, (line) => {
      setLines((prev) => {
        const next = [...prev, line];
        return next.length > 800 ? next.slice(-800) : next;
      });
    });
    return () => {
      mounted = false;
      unsub();
    };
  }, [server.id, server.running]);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && autoScroll && stickBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [lines, autoScroll]);

  function onScroll() {
    const el = scrollRef.current;
    if (!el) return;
    const dist = el.scrollHeight - el.clientHeight - el.scrollTop;
    stickBottomRef.current = dist <= 28;
  }

  const counts = useMemo(() => {
    let warn = 0;
    let error = 0;
    for (const line of lines) {
      const lvl = classifyConsoleLine(line);
      if (lvl === 'warn') warn += 1;
      else if (lvl === 'error') error += 1;
    }
    return { warn, error };
  }, [lines]);

  const filteredLines = useMemo(() => {
    const q = search.trim().toLowerCase();
    return lines.filter((line) => {
      if (levelFilter !== 'all' && classifyConsoleLine(line) !== levelFilter) {
        return false;
      }
      if (!q) return true;
      return stripAnsi(line).toLowerCase().includes(q);
    });
  }, [lines, levelFilter, search]);

  async function onSendRcon(e: FormEvent) {
    e.preventDefault();
    const cmd = command.trim();
    if (!cmd) return;
    setSending(true);
    setRconError(null);
    try {
      setLines((prev) => [...prev, `> [RCON] ${cmd}`]);
      setCmdHistory((prev) => [cmd, ...prev.filter((c) => c !== cmd)].slice(0, 50));
      setHistoryIdx(-1);
      const res = await api.sendRcon(server.id, cmd);
      if (res.output) {
        setLines((prev) => [...prev, ...res.output.split('\n')]);
      }
      setCommand('');
    } catch (err) {
      setRconError(err instanceof ApiError ? err.detail : 'Failed to send RCON command');
    } finally {
      setSending(false);
    }
  }

  function onInputKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (cmdHistory.length === 0) return;
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      const next = Math.min(historyIdx + 1, cmdHistory.length - 1);
      setHistoryIdx(next);
      setCommand(cmdHistory[next] ?? '');
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      const next = historyIdx - 1;
      if (next < 0) {
        setHistoryIdx(-1);
        setCommand('');
      } else {
        setHistoryIdx(next);
        setCommand(cmdHistory[next] ?? '');
      }
    }
  }

  function copyLogs() {
    if (filteredLines.length === 0 || !navigator.clipboard) return;
    void navigator.clipboard.writeText(filteredLines.map(stripAnsi).join('\n'));
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1800);
  }

  return (
    <div className="ssm-card overflow-hidden flex flex-col">
      <div
        className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 border-b"
        style={{ borderColor: 'var(--border)' }}
      >
        <div className="flex items-center gap-2 text-sm font-semibold">
          <Terminal className="h-4 w-4" style={{ color: 'var(--accent)' }} />
          Live Container Console
          <span className="text-xs font-mono font-normal" style={{ color: 'var(--ink-muted)' }}>
            {server.rcon_port > 0 ? `· RCON :${server.rcon_port}` : '· RCON off'}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div
            className="inline-flex p-0.5 rounded-lg border text-xs"
            style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
          >
            <button
              type="button"
              onClick={() => setLevelFilter('all')}
              className="px-2 py-0.5 rounded font-medium cursor-pointer"
              style={{
                backgroundColor: levelFilter === 'all' ? 'var(--surface)' : 'transparent',
                color: levelFilter === 'all' ? 'var(--ink)' : 'var(--ink-muted)',
              }}
            >
              All ({lines.length})
            </button>
            <button
              type="button"
              onClick={() => setLevelFilter('warn')}
              className="px-2 py-0.5 rounded font-medium cursor-pointer"
              style={{
                backgroundColor: levelFilter === 'warn' ? 'var(--surface)' : 'transparent',
                color: levelFilter === 'warn' ? '#fbbf24' : 'var(--ink-muted)',
              }}
            >
              Warn ({counts.warn})
            </button>
            <button
              type="button"
              onClick={() => setLevelFilter('error')}
              className="px-2 py-0.5 rounded font-medium cursor-pointer"
              style={{
                backgroundColor: levelFilter === 'error' ? 'var(--surface)' : 'transparent',
                color: levelFilter === 'error' ? '#fb7185' : 'var(--ink-muted)',
              }}
            >
              Error ({counts.error})
            </button>
          </div>

          <div className="relative">
            <Search
              className="h-3.5 w-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--ink-muted)' }}
            />
            <input
              className="ssm-input text-xs py-1 pl-8 pr-6 w-40 sm:w-48"
              placeholder="Filter logs..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            {search && (
              <button
                type="button"
                onClick={() => setSearch('')}
                className="absolute right-1.5 top-1/2 -translate-y-1/2 cursor-pointer"
                style={{ color: 'var(--ink-muted)' }}
                aria-label="Clear filter"
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => {
              const next = !autoScroll;
              setAutoScroll(next);
              if (next && scrollRef.current) {
                stickBottomRef.current = true;
                scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
              }
            }}
            className="ssm-btn-secondary text-xs py-1 px-2"
            style={
              autoScroll
                ? { borderColor: 'var(--accent)', color: 'var(--accent)' }
                : undefined
            }
            title={autoScroll ? 'Auto-scroll enabled' : 'Auto-scroll paused'}
          >
            <ArrowDownToLine className="h-3.5 w-3.5" />
            Follow
          </button>

          <button
            type="button"
            onClick={copyLogs}
            className="ssm-btn-secondary text-xs py-1 px-2"
            disabled={filteredLines.length === 0}
            title="Copy visible log lines"
          >
            {copied ? <Check className="h-3.5 w-3.5" style={{ color: 'var(--ok)' }} /> : <Copy className="h-3.5 w-3.5" />}
          </button>

          <button
            type="button"
            onClick={() => setLines([])}
            className="ssm-btn-secondary text-xs py-1 px-2"
            disabled={lines.length === 0}
            title="Clear console view"
          >
            <Eraser className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div
        ref={scrollRef}
        onScroll={onScroll}
        className="bg-[#0b1017] text-[#e2e8f0] font-mono text-xs p-3.5 h-[440px] overflow-y-auto space-y-0.5 leading-relaxed"
      >
        {filteredLines.length === 0 ? (
          <div className="text-slate-500 p-1">
            {lines.length === 0
              ? server.running
                ? 'Waiting for server output...'
                : 'Server is stopped. Start the server or install game files to view live output.'
              : 'No console lines match the current filter.'}
          </div>
        ) : (
          filteredLines.map((line, i) => {
            const level = classifyConsoleLine(line);
            const bg = LEVEL_STYLES[level].rowBg;
            return (
              <div
                key={i}
                className="whitespace-pre-wrap break-all px-1.5 py-0.5 rounded"
                style={bg ? { backgroundColor: bg } : undefined}
              >
                <ColoredLine line={line} />
              </div>
            );
          })
        )}
      </div>

      <form
        onSubmit={onSendRcon}
        className="p-3 border-t space-y-2"
        style={{ borderColor: 'var(--border)' }}
      >
        <div className="flex gap-2">
          <input
            className="ssm-input font-mono text-xs"
            placeholder={
              server.rcon_port > 0
                ? 'Send Source RCON command (e.g. players, save, quit) — Up/Down for history...'
                : 'Configure an RCON port in Container & Runtime to run remote commands'
            }
            disabled={sending || !server.running || server.rcon_port === 0}
            value={command}
            onChange={(e) => setCommand(e.target.value)}
            onKeyDown={onInputKeyDown}
          />
          <button
            type="submit"
            className="ssm-btn-primary shrink-0"
            disabled={sending || !server.running || server.rcon_port === 0 || !command.trim()}
          >
            <Send className="h-4 w-4" />
            Send
          </button>
        </div>
        {rconError && (
          <p role="alert" className="text-xs" style={{ color: 'var(--danger)' }}>
            {rconError}
          </p>
        )}
      </form>
    </div>
  );
}
