import {
  isXPostStatusUrl,
  parseXEmbedFallback,
} from '@/shell/xEmbedFallback';
import { isYouTubeUrl, parseYouTubeEmbedFallback } from '@/shell/youtubeEmbedFallback';
import { isMediaEmbedUrl, parseMediaEmbedFallback } from '@/shell/mediaEmbedFallback';
import { isSocialEmbedUrl, parseSocialEmbedFallback } from '@/shell/socialEmbedFallback';
import type {
  PageDetail,
  PageRichBlocksResult,
  RichCalcBlock,
  RichCalcLine,
  RichChartBlock,
  RichDataviewBlock,
  RichDiagramBlock,
  RichInlineCalc,
  RichMediaEmbedBlock,
  RichSocialEmbedBlock,
  RichTableBlock,
  RichTableCell,
  RichTransclusion,
  RichXEmbedBlock,
  RichYouTubeEmbedBlock,
} from '../../protocol';
import { normalizeForMatch } from './blocks';

function escapeMockXml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

function evaluateSimpleMockExpr(
  rawExpr: string,
  scope: Map<string, number>,
): { value?: string; error?: string; numeric?: number } {
  let expr = rawExpr.trim();
  if (!expr) return {};

  let assigned: string | null = null;
  const assignMatch = /^([A-Za-z_][\w]*)\s*=\s*(.+)$/.exec(expr);
  if (assignMatch) {
    assigned = assignMatch[1]!;
    expr = assignMatch[2]!.trim();
  }

  const kmMatch = /^(-?\d+(?:[.,]\d+)?)\s*km\s+(?:to|in|na|->)\s*m$/i.exec(expr);
  if (kmMatch) {
    const km = Number(kmMatch[1]!.replace(',', '.'));
    const meters = km * 1000;
    if (assigned) scope.set(assigned, meters);
    return { value: `${meters} m`, numeric: meters };
  }

  const pctMatch =
    /^(-?\d+(?:[.,]\d+)?)\s*(PLN|EUR|USD|zł)?\s*([+-])\s*(\d+(?:[.,]\d+)?)%$/i.exec(expr);
  if (pctMatch) {
    const base = Number(pctMatch[1]!.replace(',', '.'));
    const currency = pctMatch[2] ?? '';
    const op = pctMatch[3]!;
    const pct = Number(pctMatch[4]!.replace(',', '.'));
    const computed = op === '+' ? base * (1 + pct / 100) : base * (1 - pct / 100);
    const rounded = Math.round(computed * 100) / 100;
    if (assigned) scope.set(assigned, rounded);
    return { value: currency ? `${rounded} ${currency}` : String(rounded), numeric: rounded };
  }

  // Substitute known numeric variables and evaluate simple binary arithmetic safely (no eval).
  const currencyMatch = /\b(PLN|EUR|USD|zł)\b/i.exec(expr);
  const currency = currencyMatch?.[1] ?? '';
  const stripped = expr.replace(/\b(PLN|EUR|USD|zł)\b/gi, '').replaceAll(',', '.').trim();
  const resolved = stripped.replace(/\b([A-Za-z_][\w]*)\b/g, (name) => {
    const v = scope.get(name);
    return v !== undefined ? String(v) : name;
  });

  const singleNum = /^-?\d+(?:\.\d+)?$/.exec(resolved);
  if (singleNum) {
    const n = Number(resolved);
    if (assigned) scope.set(assigned, n);
    return { value: currency ? `${n} ${currency}` : String(n), numeric: n };
  }

  const binMatch = /^(-?\d+(?:\.\d+)?)\s*([+\-*/])\s*(-?\d+(?:\.\d+)?)$/.exec(resolved);
  if (binMatch) {
    const a = Number(binMatch[1]!);
    const op = binMatch[2]!;
    const b = Number(binMatch[3]!);
    if (op === '/' && b === 0) {
      return { error: 'Division by zero' };
    }
    const result = op === '+' ? a + b : op === '-' ? a - b : op === '*' ? a * b : a / b;
    const rounded = Math.round(result * 10000) / 10000;
    if (assigned) scope.set(assigned, rounded);
    return { value: currency ? `${rounded} ${currency}` : String(rounded), numeric: rounded };
  }

  return { error: `Cannot evaluate: ${rawExpr.trim()}` };
}

function buildMockDiagramSvg(source: string, dark: boolean): string {
  const bg = dark ? '#141417' : '#f0f2f5';
  const fill = dark ? '#1c1c20' : '#ffffff';
  const stroke = dark ? '#ff7a66' : '#b8461c';
  const fg = dark ? '#ededf0' : '#1f2430';
  const firstLine = source.split('\n').find((line) => line.trim().length > 0)?.trim() ?? 'Diagram';
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 96" width="320" height="96" role="img" class="brulion-diagram">`,
    `<title>${escapeMockXml(firstLine)}</title>`,
    `<rect x="4" y="4" width="312" height="88" rx="8" fill="${bg}" stroke="${stroke}" stroke-width="1.5"/>`,
    `<rect x="28" y="26" width="108" height="44" rx="6" fill="${fill}" stroke="${stroke}" stroke-width="1.5"/>`,
    `<rect x="184" y="26" width="108" height="44" rx="6" fill="${fill}" stroke="${stroke}" stroke-width="1.5"/>`,
    `<path d="M136 48 L184 48" fill="none" stroke="${stroke}" stroke-width="1.5"/>`,
    `<text x="82" y="48" font-size="13" text-anchor="middle" dominant-baseline="central" fill="${fg}">${escapeMockXml(firstLine.slice(0, 14))}</text>`,
    `<text x="238" y="48" font-size="13" text-anchor="middle" dominant-baseline="central" fill="${fg}">SVG</text>`,
    `</svg>`,
  ].join('\n');
}

function buildMockChartSvg(title: string, dark: boolean): string {
  const bg = dark ? '#141417' : '#f0f2f5';
  const bar = dark ? '#ff7a66' : '#b8461c';
  const fg = dark ? '#ededf0' : '#1f2430';
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 120" width="320" height="120" role="img" class="brulion-diagram">`,
    `<title>${escapeMockXml(title)}</title>`,
    `<rect x="4" y="4" width="312" height="112" rx="8" fill="${bg}"/>`,
    `<rect x="48" y="54" width="44" height="44" rx="3" fill="${bar}"/>`,
    `<rect x="136" y="34" width="44" height="64" rx="3" fill="${bar}"/>`,
    `<rect x="224" y="44" width="44" height="54" rx="3" fill="${bar}"/>`,
    `<text x="160" y="20" font-size="13" font-weight="bold" text-anchor="middle" dominant-baseline="central" fill="${fg}">${escapeMockXml(title)}</text>`,
    `</svg>`,
  ].join('\n');
}

export function computeMockRichBlocks(
  page: PageDetail,
  pages: Map<string, PageDetail>,
  dark: boolean,
): PageRichBlocksResult {
  const content = page.content;
  const lines = content.split('\n');
  const scope = new Map<string, number>();

  for (const prop of page.properties) {
    const n = Number(prop.value.replace(',', '.').replace(/[^\d.-]/g, ''));
    if (Number.isFinite(n) && prop.value.trim().length > 0) {
      scope.set(prop.key.toLowerCase(), n);
    }
  }

  const calcBlocks: RichCalcBlock[] = [];
  const inlineCalcs: RichInlineCalc[] = [];
  const tables: RichTableBlock[] = [];
  const dataviews: RichDataviewBlock[] = [];
  const diagrams: RichDiagramBlock[] = [];
  const charts: RichChartBlock[] = [];
  const transclusions: RichTransclusion[] = [];

  const fencedLines = new Set<number>();
  let openLang: string | null = null;
  let openStart = 0;
  let openBody: string[] = [];

  for (let i = 0; i < lines.length; i += 1) {
    const rawLine = lines[i] ?? '';
    const trimmed = rawLine.trim();
    if (openLang === null) {
      const openMatch = /^(?:[-*+]\s+)?(?:```|~~~)([A-Za-z0-9_-]*)/.exec(trimmed);
      if (openMatch) {
        fencedLines.add(i);
        openLang = (openMatch[1] ?? '').toLowerCase();
        openStart = i;
        openBody = [];
      }
    } else {
      fencedLines.add(i);
      if (/^(?:```+|~~~+)$/.test(trimmed)) {
        const source = openBody.join('\n');
        if (openLang === 'calc') {
          const calcLines: RichCalcLine[] = [];
          openBody.forEach((calcLine, idx) => {
            const cTrim = calcLine.trim();
            if (!cTrim || cTrim.startsWith('#') || cTrim.startsWith('//')) return;
            const res = evaluateSimpleMockExpr(cTrim, scope);
            calcLines.push({
              line: idx,
              expression: calcLine,
              result: res.value,
              error: res.error,
            });
          });
          calcBlocks.push({ index: calcBlocks.length, startLine: openStart, source, lines: calcLines });
        } else if (openLang === 'mermaid') {
          const first = source.trim().split(/\s+/)[0] ?? '';
          if (['flowchart', 'graph', 'sequenceDiagram', 'pie'].includes(first)) {
            diagrams.push({
              index: diagrams.length,
              startLine: openStart,
              source,
              svg: buildMockDiagramSvg(source, dark),
            });
          } else {
            diagrams.push({
              index: diagrams.length,
              startLine: openStart,
              source,
              error: 'Unknown Mermaid diagram type.',
            });
          }
        } else if (openLang === 'chart') {
          const titleLine = openBody.find((l) => /^title\s*:/i.test(l.trim()));
          const title = titleLine ? titleLine.split(':').slice(1).join(':').trim() : 'Chart';
          charts.push({
            index: charts.length,
            startLine: openStart,
            source,
            title,
            description: `${title} preview`,
            svg: buildMockChartSvg(title, dark),
          });
        } else if (openLang === 'dataview') {
          const firstWord = (source.trim().split(/\s+/)[0] ?? '').toUpperCase();
          const fromTagMatch = /FROM\s+#([\p{L}\p{N}_/-]+)/iu.exec(source);
          const wantedTag = fromTagMatch?.[1]?.toLowerCase();
          const matchedPages = Array.from(pages.values()).filter(
            (candidate) =>
              !wantedTag || candidate.tags.some((tag) => tag.toLowerCase() === wantedTag),
          );
          if (firstWord === 'TABLE') {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'table',
              columns: ['File', 'Folder'],
              rows: matchedPages.map((p) => [
                { text: p.title, pageId: p.id },
                { text: p.folderName },
              ]),
              items: [],
              total: matchedPages.length,
            });
          } else if (firstWord === 'LIST') {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'list',
              columns: [],
              rows: [],
              items: matchedPages.map((p) => ({ text: p.title, pageId: p.id })),
              total: matchedPages.length,
            });
          } else if (firstWord === 'TASK') {
            const taskItems = matchedPages.flatMap((p) =>
              p.blocks
                .filter((b) => b.isTask)
                .map((b) => ({
                  text: b.text,
                  pageId: p.id,
                  groupLabel: p.title,
                  date: b.due,
                  done: Boolean(b.done),
                })),
            );
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'task',
              columns: [],
              rows: [],
              items: taskItems,
              total: taskItems.length,
            });
          } else if (firstWord === 'CALENDAR') {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'calendar',
              columns: [],
              rows: [],
              items: matchedPages.map((p) => ({
                text: p.title,
                pageId: p.id,
                date: '2026-12-07',
              })),
              total: matchedPages.length,
            });
          } else {
            dataviews.push({
              index: dataviews.length,
              startLine: openStart,
              source,
              kind: 'error',
              columns: [],
              rows: [],
              items: [],
              total: 0,
              error: `Unsupported Dataview query: ${firstWord || 'empty'}`,
            });
          }
        }
        openLang = null;
        openBody = [];
      } else {
        openBody.push(rawLine);
      }
    }
  }

  // Inline `{= expr}` and `` `= expr` `` outside fenced code blocks
  lines.forEach((lineText, lineIdx) => {
    if (fencedLines.has(lineIdx)) return;
    for (const match of lineText.matchAll(/\{=([^}\n]+)\}|`=\s*([^`\n]+)`/g)) {
      const token = match[0]!;
      const expression = (match[1] ?? match[2] ?? '').trim();
      if (!expression) continue;
      const res = evaluateSimpleMockExpr(expression, new Map(scope));
      inlineCalcs.push({
        line: lineIdx,
        token,
        expression,
        result: res.value,
        error: res.error,
      });
    }
  });

  // Simple GFM tables with `=SUM(...)` support
  let rowCursor = 0;
  while (rowCursor + 1 < lines.length) {
    if (fencedLines.has(rowCursor)) {
      rowCursor += 1;
      continue;
    }
    const headerLine = (lines[rowCursor] ?? '').trim();
    const delimLine = (lines[rowCursor + 1] ?? '').trim();
    if (headerLine.includes('|') && /^\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?$/.test(delimLine)) {
      const splitRow = (row: string) =>
        row
          .replace(/^\|/, '')
          .replace(/\|$/, '')
          .split('|')
          .map((c) => c.trim());
      const headers = splitRow(headerLine);
      const startLine = rowCursor;
      rowCursor += 2;
      const rawRows: string[][] = [];
      while (rowCursor < lines.length && !fencedLines.has(rowCursor)) {
        const bodyLine = (lines[rowCursor] ?? '').trim();
        if (!bodyLine || !bodyLine.includes('|')) break;
        const cells = splitRow(bodyLine);
        while (cells.length < headers.length) cells.push('');
        rawRows.push(cells.slice(0, headers.length));
        rowCursor += 1;
      }
      let hasFormulas = false;
      const evaluatedCells: RichTableCell[][] = rawRows.map((row, rIdx) =>
        row.map((cell, cIdx) => {
          if (!cell.startsWith('=')) {
            return { value: cell, isFormula: false };
          }
          hasFormulas = true;
          const formula = cell.slice(1).trim();
          const sumMatch = /^SUM\(\s*([A-Z])(\d+)\s*:\s*([A-Z])(\d+)\s*\)$/i.exec(formula);
          if (sumMatch) {
            const col = sumMatch[1]!.toUpperCase().charCodeAt(0) - 65;
            const r1 = Number(sumMatch[2]!) - 1;
            const r2 = Number(sumMatch[4]!) - 1;
            let total = 0;
            for (let r = Math.max(0, r1); r <= Math.min(rawRows.length - 1, r2); r += 1) {
              if (r === rIdx && col === cIdx) continue;
              const n = Number((rawRows[r]?.[col] ?? '').replace(',', '.'));
              if (Number.isFinite(n)) total += n;
            }
            return { value: String(total), isFormula: true };
          }
          const evalRes = evaluateSimpleMockExpr(formula, new Map(scope));
          return {
            value: evalRes.value ?? '#ERR',
            isFormula: true,
            error: evalRes.error,
          };
        }),
      );
      // Rust writes one alignment per column: `center`, `right`, else `left`.
      const alignments = headers.map((_, col) => {
        const sep = splitRow(delimLine)[col] ?? '';
        if (sep.startsWith(':') && sep.endsWith(':')) return 'center';
        return sep.endsWith(':') ? 'right' : 'left';
      });
      tables.push({
        index: tables.length,
        startLine,
        headers,
        alignments,
        rows: rawRows,
        evaluatedCells,
        hasFormulas,
      });
    } else {
      rowCursor += 1;
    }
  }

  // Transclusions: `![[Page]]` (non-attachment, non-X-post) & `((block-id))`
  const seenTokens = new Set<string>();
  const allPages = Array.from(pages.values());
  for (const match of content.matchAll(/!\[\[([^\]\n]+)\]\]|\(\(([A-Za-z0-9_-]+)\)\)/g)) {
    const token = match[0]!;
    if (seenTokens.has(token)) continue;
    if (match[1]) {
      const targetRaw = match[1].split('|')[0]?.split('#')[0]?.trim() ?? '';
      if (
        /\.(?:png|jpe?g|gif|webp|svg|pdf|mp3|wav|mp4)$/i.test(targetRaw) ||
        isXPostStatusUrl(targetRaw) ||
        isYouTubeUrl(targetRaw) ||
        isMediaEmbedUrl(targetRaw) ||
        isSocialEmbedUrl(targetRaw)
      ) {
        continue;
      }
      seenTokens.add(token);
      const target = allPages.find((p) => normalizeForMatch(p.title) === normalizeForMatch(targetRaw));
      if (target) {
        transclusions.push({
          kind: 'page',
          token,
          targetPageId: target.id,
          targetTitle: target.title,
          snippet: target.blocks
            .map((b) => b.text)
            .filter(Boolean)
            .slice(0, 3)
            .join(' · '),
          found: true,
        });
      } else {
        transclusions.push({
          kind: 'page',
          token,
          targetTitle: targetRaw,
          snippet: '',
          found: false,
        });
      }
    } else if (match[2]) {
      const blockId = match[2];
      seenTokens.add(token);
      let foundPage: PageDetail | undefined;
      let foundSnippet = '';
      for (const candidate of allPages) {
        const matchedBlock = candidate.blocks.find(
          (b) => b.id === blockId || b.blockId === blockId || b.text.includes(`^${blockId}`),
        );
        if (matchedBlock) {
          foundPage = candidate;
          foundSnippet = matchedBlock.text.replace(`^${blockId}`, '').trim();
          break;
        }
      }
      transclusions.push({
        kind: 'block',
        token,
        targetPageId: foundPage?.id,
        targetTitle: foundPage?.title ?? blockId,
        snippet: foundSnippet,
        found: Boolean(foundPage),
      });
    }
  }

  const xEmbeds: RichXEmbedBlock[] = [];
  const youtubeEmbeds: RichYouTubeEmbedBlock[] = [];
  const mediaEmbeds: RichMediaEmbedBlock[] = [];
  const socialEmbeds: RichSocialEmbedBlock[] = [];
  for (const blk of page.blocks) {
    const parsedX = parseXEmbedFallback(blk.text, xEmbeds.length);
    if (parsedX) {
      xEmbeds.push(parsedX);
      continue;
    }
    const parsedYt = parseYouTubeEmbedFallback(blk.text, youtubeEmbeds.length);
    if (parsedYt) {
      youtubeEmbeds.push(parsedYt);
      continue;
    }
    const parsedMedia = parseMediaEmbedFallback(blk.text, mediaEmbeds.length);
    if (parsedMedia) {
      mediaEmbeds.push(parsedMedia);
      continue;
    }
    const parsedSocial = parseSocialEmbedFallback(blk.text, socialEmbeds.length);
    if (parsedSocial) {
      socialEmbeds.push(parsedSocial);
    }
  }

  return {
    pageId: page.id,
    calcBlocks,
    inlineCalcs,
    tables,
    dataviews,
    diagrams,
    charts,
    transclusions,
    ...(xEmbeds.length > 0 ? { xEmbeds } : {}),
    ...(youtubeEmbeds.length > 0 ? { youtubeEmbeds } : {}),
    ...(mediaEmbeds.length > 0 ? { mediaEmbeds } : {}),
    ...(socialEmbeds.length > 0 ? { socialEmbeds } : {}),
  };
}

