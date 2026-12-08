/**
 * Janus client logging. One place for every error: structured, deduplicated, and privacy-safe
 * (wallet addresses and signatures are shortened before anything is printed or kept).
 * Recent entries stay in memory for debugging: `window.__janus.errors()`.
 */
type Level = 'error' | 'warn' | 'info';
export interface LogEntry {
  at: number;
  level: Level;
  scope: string;
  message: string;
  errorId?: string;
  status?: number;
  context?: Record<string, unknown>;
}

const RING_MAX = 100;
const DEDUPE_MS = 10_000;
const ring: LogEntry[] = [];
const lastSeen = new Map<string, number>();

/** Shorten base58 runs that look like Solana addresses/signatures: `abcd…wxyz`. */
export function redact(text: string): string {
  return text.replace(/[1-9A-HJ-NP-Za-km-z]{32,88}/g, (m) => `${m.slice(0, 4)}…${m.slice(-4)}`);
}

function describe(err: unknown): { message: string; errorId?: string; status?: number; code?: string } {
  if (err && typeof err === 'object') {
    const e = err as any;
    return {
      message: String(e.message ?? e.reason ?? e),
      errorId: e.errorId,
      status: typeof e.status === 'number' ? e.status : undefined,
      code: e.code,
    };
  }
  return { message: String(err) };
}

function safeContext(ctx?: Record<string, unknown>): Record<string, unknown> | undefined {
  if (!ctx) return undefined;
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(ctx)) out[k] = typeof v === 'string' ? redact(v) : v;
  return out;
}

function write(level: Level, scope: string, err: unknown, context?: Record<string, unknown>) {
  const d = describe(err);
  const message = redact(d.message).slice(0, 500);
  const key = `${level}|${scope}|${d.code || ''}|${message}`;
  const now = Date.now();
  const prev = lastSeen.get(key);
  lastSeen.set(key, now);
  if (lastSeen.size > 500) lastSeen.clear();
  const entry: LogEntry = { at: now, level, scope, message, errorId: d.errorId, status: d.status, context: safeContext(context) };
  ring.push(entry);
  if (ring.length > RING_MAX) ring.shift();
  // Same failure repeating (e.g. a poll while offline): keep it in the ring, print once per window.
  if (prev && now - prev < DEDUPE_MS) return;
  const tag = `[janus:${scope}]`;
  const extra = { ...(d.errorId ? { errorId: d.errorId } : {}), ...(d.status ? { status: d.status } : {}), ...(entry.context || {}) };
  const fn = level === 'error' ? console.error : level === 'warn' ? console.warn : console.info;
  Object.keys(extra).length ? fn(tag, message, extra) : fn(tag, message);
}

export const log = {
  error: (scope: string, err: unknown, context?: Record<string, unknown>) => write('error', scope, err, context),
  warn: (scope: string, err: unknown, context?: Record<string, unknown>) => write('warn', scope, err, context),
  info: (scope: string, msg: unknown, context?: Record<string, unknown>) => write('info', scope, msg, context),
  recent: () => ring.slice(),
};

if (typeof window !== 'undefined') {
  (window as any).__janus = { ...((window as any).__janus || {}), errors: () => log.recent() };
}
