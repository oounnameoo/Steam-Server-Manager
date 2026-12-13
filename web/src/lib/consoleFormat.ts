export type ConsoleLevel = 'error' | 'warn' | 'success' | 'rcon' | 'debug' | 'info';

export interface AnsiSegment {
  text: string;
  color?: string;
  bold?: boolean;
  dim?: boolean;
}

const ANSI_COLORS: Record<number, string> = {
  30: '#64748b',
  31: '#f87171',
  32: '#34d399',
  33: '#fbbf24',
  34: '#60a5fa',
  35: '#c084fc',
  36: '#22d3ee',
  37: '#e2e8f0',
  90: '#94a3b8',
  91: '#fda4af',
  92: '#6ee7b7',
  93: '#fde047',
  94: '#93c5fd',
  95: '#d8b4fe',
  96: '#67e8f9',
  97: '#f8fafc',
};

const ANSI_REGEX = /\x1b\[([0-9;]*)([A-Za-z])/g;

/**
 * Parses ANSI SGR color sequences (`\x1b[...m`) into styled segments while
 * stripping cursor/erase CSI sequences cleanly.
 */
export function parseAnsiLine(line: string): { hasAnsi: boolean; segments: AnsiSegment[] } {
  const segments: AnsiSegment[] = [];
  let hasAnsi = false;
  let lastIndex = 0;
  let curColor: string | undefined;
  let bold = false;
  let dim = false;

  ANSI_REGEX.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = ANSI_REGEX.exec(line)) !== null) {
    hasAnsi = true;
    if (match.index > lastIndex) {
      segments.push({
        text: line.slice(lastIndex, match.index),
        color: curColor,
        bold,
        dim,
      });
    }
    lastIndex = ANSI_REGEX.lastIndex;

    const finalChar = match[2];
    if (finalChar !== 'm') {
      continue;
    }
    const rawParams = match[1];
    const codes = rawParams === '' ? [0] : rawParams.split(';').map((n) => Number.parseInt(n, 10) || 0);
    for (const code of codes) {
      if (code === 0) {
        curColor = undefined;
        bold = false;
        dim = false;
      } else if (code === 1) {
        bold = true;
      } else if (code === 2) {
        dim = true;
      } else if (code === 22) {
        bold = false;
        dim = false;
      } else if (code === 39) {
        curColor = undefined;
      } else if (ANSI_COLORS[code]) {
        curColor = ANSI_COLORS[code];
      }
    }
  }

  if (lastIndex < line.length) {
    segments.push({
      text: line.slice(lastIndex),
      color: curColor,
      bold,
      dim,
    });
  }

  return { hasAnsi, segments };
}

export function stripAnsi(line: string): string {
  return line.replace(ANSI_REGEX, '');
}

export function classifyConsoleLine(rawLine: string): ConsoleLevel {
  const line = stripAnsi(rawLine).trimStart();
  if (!line) return 'info';

  if (line.startsWith('> [RCON]') || line.startsWith('[RCON]')) {
    return 'rcon';
  }
  if (
    /^ERROR\b/i.test(line) ||
    /^FATAL\b/i.test(line) ||
    /\[(ERROR|FATAL|STDERR)\]/i.test(line) ||
    /^(ERROR!|Exception thrown|java\.(lang|io|nio|util)\.|Caused by:)/i.test(line) ||
    /^\s*at\s+[\w.$<>]+\(/.test(rawLine)
  ) {
    return 'error';
  }
  if (
    /^WARN\b/i.test(line) ||
    /^WARNING\b/i.test(line) ||
    /\[(WARN|WARNING)\]/i.test(line) ||
    /\b(anti-?cheat|kicked|mismatch|failed to)\b/i.test(line)
  ) {
    return 'warn';
  }
  if (
    /\*{3}\s*SERVER STARTED\s*\*{3}/i.test(line) ||
    /^Success\.\s+/i.test(line) ||
    /\bRCON:\s*listening/i.test(line) ||
    /\bConnected new client\b/i.test(line) ||
    /\bfully connected\b/i.test(line)
  ) {
    return 'success';
  }
  if (/^DEBUG\b/i.test(line) || /\[DEBUG\]/i.test(line)) {
    return 'debug';
  }
  return 'info';
}

export interface SemanticParts {
  timestamp?: string;
  levelTag?: string;
  category?: string;
  meta?: string;
  body: string;
}

// Matches Project Zomboid server console format:
//   "[09-12-26 11:17:17.607] WARN : General      f:0 st:2,198,662,906 at Method > Message"
//   "WARN : Script       f:0 st:2,198,663,013> Message"
const PZ_LINE_RE =
  /^(\[\d{2}-\d{2}-\d{2}\s+[\d:.]+\]\s*)?(LOG|WARN|ERROR|DEBUG)\s*:\s*([A-Za-z0-9_.-]+)(\s+[^>]*)?(>\s*)(.*)$/i;

// Matches bracketed logs: "[12:34:56] [Server/INFO]: Message" or "[2026-12-09 12:00:00] [WARN] Message"
const BRACKET_LINE_RE =
  /^(\[[\d\-T:\s.]+\]\s*)?(\[(?:[^\]/]+\/)?(?:INFO|WARN|WARNING|ERROR|FATAL|DEBUG)\]:?\s*)(.*)$/i;

export function splitSemanticParts(line: string): SemanticParts {
  const pz = PZ_LINE_RE.exec(line);
  if (pz) {
    return {
      timestamp: pz[1]?.trim() || undefined,
      levelTag: pz[2].toUpperCase(),
      category: pz[3],
      meta: pz[4]?.trim() || undefined,
      body: pz[6],
    };
  }
  const br = BRACKET_LINE_RE.exec(line);
  if (br) {
    return {
      timestamp: br[1]?.trim() || undefined,
      levelTag: br[2].trim(),
      body: br[3],
    };
  }
  return { body: line };
}
