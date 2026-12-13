import { describe, expect, it } from 'vitest';
import { classifyConsoleLine, parseAnsiLine, splitSemanticParts, stripAnsi } from './consoleFormat';

describe('consoleFormat', () => {
  it('parses ANSI SGR colors and strips control sequences', () => {
    const raw = '\x1b[1;31mERROR:\x1b[0m \x1b[32mRecovered\x1b[0m';
    const parsed = parseAnsiLine(raw);
    expect(parsed.hasAnsi).toBe(true);
    expect(parsed.segments[0]).toMatchObject({ text: 'ERROR:', bold: true, color: '#f87171' });
    expect(parsed.segments[2]).toMatchObject({ text: 'Recovered', color: '#34d399' });
    expect(stripAnsi(raw)).toBe('ERROR: Recovered');
  });

  it('classifies Project Zomboid and general log levels', () => {
    expect(classifyConsoleLine('WARN : General f:0 st:123> Missing icon')).toBe('warn');
    expect(classifyConsoleLine('ERROR: Multiplayer f:0> bad packet')).toBe('error');
    expect(classifyConsoleLine('Network *** SERVER STARTED ****')).toBe('success');
    expect(classifyConsoleLine('> [RCON] players')).toBe('rcon');
    expect(classifyConsoleLine('LOG  : General f:0 st:123> LOADING ASSETS')).toBe('info');
  });

  it('splits Project Zomboid log lines into structured colored parts', () => {
    const parts = splitSemanticParts(
      '[09-12-26 11:17:17.607] WARN : Script       f:0 st:2,198,663,013 at ModelScript.check > no such model',
    );
    expect(parts.timestamp).toBe('[09-12-26 11:17:17.607]');
    expect(parts.levelTag).toBe('WARN');
    expect(parts.category).toBe('Script');
    expect(parts.meta).toBe('f:0 st:2,198,663,013 at ModelScript.check');
    expect(parts.body).toBe('no such model');
  });
});
