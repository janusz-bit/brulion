import { useCallback, useRef, type CSSProperties, type ReactNode } from 'react';
import {
  openExternalUrl,
  type PtyKeyModifiersDto,
  type PtyLinkDto,
  type PtyRowDto,
  type PtySpanDto,
} from '@/rpc';

/** How long the keys after a paste wait for the clipboard's answer. */
export const PASTE_WAIT_MS = 5_000;

export interface TerminalInputPayload {
  data?: string;
  keyName?: string;
  modifiers?: PtyKeyModifiersDto;
  isPaste?: boolean;
}

interface SessionInputQueue {
  /** Settles when everything queued so far has been written (or has failed). */
  tail: Promise<void>;
  /** The session was closed: what is still queued is dropped, not sent. */
  closed: boolean;
}

/**
 * Serializes terminal input per session strictly in press order so rapid keystrokes,
 * Polish multi-byte characters, pastes, and command-bar lines can never overtake one another
 * across async Tauri IPC or remote HTTP round-trips.
 */
export function useTerminalInputQueue<TPayload = TerminalInputPayload>(
  writer: (sessionId: string, payload: TPayload) => Promise<unknown>,
) {
  const queuesRef = useRef(new Map<string, SessionInputQueue>());
  const writerRef = useRef(writer);
  writerRef.current = writer;

  const send = useCallback(
    (sessionId: string, payload: TPayload | Promise<TPayload | null>): Promise<void> => {
      const queues = queuesRef.current;
      let queue = queues.get(sessionId);
      if (!queue) {
        queue = { tail: Promise.resolve(), closed: false };
        queues.set(sessionId, queue);
      }
      const own = queue;
      const pending = Promise.resolve(payload);
      // Handled here too so a payload that fails before its turn triggers no unhandled rejection.
      pending.catch(() => {});
      const written = own.tail.then(async () => {
        if (own.closed) return;
        const input = await pending;
        if (!input || own.closed) return;
        await writerRef.current(sessionId, input);
      });
      own.tail = written.catch(() => {});
      return written;
    },
    [],
  );

  const drop = useCallback((sessionId: string) => {
    const queue = queuesRef.current.get(sessionId);
    if (!queue) return;
    queue.closed = true;
    queuesRef.current.delete(sessionId);
  }, []);

  return { send, drop };
}

const ANSI_NAME_TO_IDX: Record<string, number> = {
  black: 0,
  red: 1,
  green: 2,
  yellow: 3,
  blue: 4,
  magenta: 5,
  cyan: 6,
  white: 7,
  bright_black: 8,
  bright_red: 9,
  bright_green: 10,
  bright_yellow: 11,
  bright_blue: 12,
  bright_magenta: 13,
  bright_cyan: 14,
  bright_white: 15,
};

const ANSI16_REF: ReadonlyArray<readonly [number, number, number]> = [
  [22, 23, 27],
  [205, 49, 49],
  [13, 188, 121],
  [229, 229, 16],
  [36, 114, 200],
  [188, 63, 188],
  [17, 168, 205],
  [229, 229, 229],
  [102, 102, 102],
  [241, 76, 76],
  [35, 209, 139],
  [245, 245, 67],
  [59, 142, 234],
  [214, 112, 214],
  [41, 184, 219],
  [255, 255, 255],
];

function nearestAnsi16Index(r: number, g: number, b: number): number {
  let bestIdx = 7;
  let bestDist = Number.POSITIVE_INFINITY;
  for (let i = 0; i < ANSI16_REF.length; i += 1) {
    const [ar, ag, ab] = ANSI16_REF[i]!;
    const dr = r - ar;
    const dg = g - ag;
    const db = b - ab;
    const dist = dr * dr + dg * dg + db * db;
    if (dist < bestDist) {
      bestDist = dist;
      bestIdx = i;
    }
  }
  return bestIdx;
}

function ansiColorToThemeIndex(color: string): number | null {
  if (color in ANSI_NAME_TO_IDX) return ANSI_NAME_TO_IDX[color]!;
  const idxMatch = /^ansi-(\d{1,3})$/.exec(color);
  if (idxMatch) {
    const n = Number(idxMatch[1]);
    if (!Number.isInteger(n) || n < 0 || n > 255) return null;
    if (n <= 15) return n;
    if (n <= 231) {
      const v = n - 16;
      const toByte = (c: number) => (c === 0 ? 0 : 55 + c * 40);
      return nearestAnsi16Index(
        toByte(Math.floor(v / 36)),
        toByte(Math.floor((v % 36) / 6)),
        toByte(v % 6),
      );
    }
    const shade = 8 + (n - 232) * 10;
    return nearestAnsi16Index(shade, shade, shade);
  }
  const rgbMatch = /^rgb:(\d{1,3}),(\d{1,3}),(\d{1,3})$/.exec(color);
  if (rgbMatch) {
    const r = Number(rgbMatch[1]);
    const g = Number(rgbMatch[2]);
    const b = Number(rgbMatch[3]);
    if (r <= 255 && g <= 255 && b <= 255) {
      return nearestAnsi16Index(r, g, b);
    }
  }
  return null;
}

export function spanStyleAndClass(span: PtySpanDto): {
  className: string;
  style?: CSSProperties;
} {
  const cls: string[] = [];

  if (span.fg) {
    const idx = ansiColorToThemeIndex(span.fg);
    if (idx != null) {
      cls.push(`cide-ansi-fg-${idx}`);
    }
  }
  if (span.bg) {
    const idx = ansiColorToThemeIndex(span.bg);
    if (idx != null) {
      cls.push(`cide-ansi-bg-${idx % 8}`);
    }
  }
  if (span.bold) cls.push('cide-ansi-b');
  if (span.dim) cls.push('cide-ansi-d');
  if (span.italic) cls.push('cide-ansi-i');
  if (span.underline) cls.push('cide-ansi-u');
  if (span.strike) cls.push('cide-ansi-s');
  if (span.inverse) cls.push('cide-ansi-inv');

  return { className: cls.join(' ') };
}

export function renderTerminalRowContent(
  row: PtyRowDto,
  onOpenLink: (link: PtyLinkDto) => void,
  hint: string,
  cursorCol?: number | null,
  allowFileLinks = true,
): ReactNode {
  const activeLinks = row.links
    ? allowFileLinks
      ? row.links
      : row.links.filter((lnk) => lnk.kind === 'url')
    : [];

  if (activeLinks.length > 0 && cursorCol == null) {
    const text = row.text;
    const parts: Array<{ key: string; text: string; link?: PtyLinkDto }> = [];
    let cursor = 0;
    for (const lnk of activeLinks) {
      const start = Math.max(cursor, Math.min(text.length, lnk.startCol));
      const end = Math.max(start, Math.min(text.length, lnk.endCol));
      if (start > cursor) {
        parts.push({ key: `t-${cursor}`, text: text.slice(cursor, start) });
      }
      if (end > start) {
        parts.push({ key: `l-${start}`, text: text.slice(start, end), link: lnk });
      }
      cursor = end;
    }
    if (cursor < text.length) {
      parts.push({ key: `t-${cursor}`, text: text.slice(cursor) });
    }
    return parts.map((p) =>
      p.link ? (
        <span
          key={p.key}
          role="link"
          tabIndex={0}
          className="cide-term__link"
          title={hint}
          onClick={(e) => {
            if (e.ctrlKey || e.metaKey || p.link!.kind === 'file') {
              e.stopPropagation();
              onOpenLink(p.link!);
            }
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              e.stopPropagation();
              onOpenLink(p.link!);
            }
          }}
        >
          {p.text}
        </span>
      ) : (
        <span key={p.key}>{p.text}</span>
      ),
    );
  }

  if (row.spans && row.spans.length > 0) {
    if (cursorCol == null) {
      return row.spans.map((sp, i) => {
        const { className, style } = spanStyleAndClass(sp);
        return className || style ? (
          <span key={i} className={className || undefined} style={style}>
            {sp.text}
          </span>
        ) : (
          <span key={i}>{sp.text}</span>
        );
      });
    }

    // Highlight active cursor cell across styled spans.
    const nodes: ReactNode[] = [];
    let col = 0;
    let placed = false;
    row.spans.forEach((sp, i) => {
      const { className, style } = spanStyleAndClass(sp);
      const chars = Array.from(sp.text);
      const spanEnd = col + chars.length;
      if (!placed && cursorCol >= col && cursorCol < spanEnd) {
        const rel = cursorCol - col;
        const before = chars.slice(0, rel).join('');
        const at = chars[rel] ?? '\u00A0';
        const after = chars.slice(rel + 1).join('');
        if (before) {
          nodes.push(
            <span key={`${i}-b`} className={className || undefined} style={style}>
              {before}
            </span>,
          );
        }
        nodes.push(
          <span
            key={`${i}-c`}
            className={`${className ? `${className} ` : ''}cide-term__cursor`.trim()}
          >
            {at}
          </span>,
        );
        if (after) {
          nodes.push(
            <span key={`${i}-a`} className={className || undefined} style={style}>
              {after}
            </span>,
          );
        }
        placed = true;
      } else {
        nodes.push(
          <span key={i} className={className || undefined} style={style}>
            {sp.text}
          </span>,
        );
      }
      col = spanEnd;
    });
    if (!placed) {
      const pad = Math.max(0, cursorCol - col);
      if (pad > 0) {
        nodes.push(<span key="pad">{' '.repeat(Math.min(pad, 200))}</span>);
      }
      nodes.push(
        <span key="cur-end" className="cide-term__cursor">
          {'\u00A0'}
        </span>,
      );
    }
    return nodes;
  }

  if (cursorCol != null) {
    const chars = Array.from(row.text);
    const before = chars.slice(0, cursorCol).join('');
    const at = chars[cursorCol] ?? '\u00A0';
    const after = chars.slice(cursorCol + 1).join('');
    return (
      <>
        {before ? <span>{before}</span> : null}
        <span className="cide-term__cursor">{at}</span>
        {after ? <span>{after}</span> : null}
      </>
    );
  }
  return row.text || '\u00A0';
}

export function computeTerminalGrid(
  width: number,
  height: number,
  fontSize: number,
): { cols: number; rows: number } {
  if (width <= 0 || height <= 0) {
    return { cols: 100, rows: 28 };
  }
  const charW = Math.max(6, fontSize * 0.62);
  const lineH = Math.max(14, fontSize * 1.4);
  const cols = Math.max(20, Math.min(300, Math.floor((width - 16) / charW)));
  const rows = Math.max(5, Math.min(120, Math.floor((height - 16) / lineH)));
  return { cols, rows };
}

export function openSafeTerminalUrl(target: string) {
  try {
    const parsed = new URL(target);
    if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
      void openExternalUrl(parsed.toString()).catch(() => {});
    }
  } catch {
    // Ignore malformed or unsupported terminal URLs.
  }
}
