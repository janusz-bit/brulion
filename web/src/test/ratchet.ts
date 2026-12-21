import { readFileSync } from 'node:fs';

export type Counts = Record<string, number>;

export interface Baseline {
  _rule: string;
  files: Record<string, Counts>;
  [extra: string]: unknown;
}

/**
 * Throws on malformed JSON, an unknown metric, a count that is not a non-negative integer,
 * or an entry whose counts are all 0.
 */
export function readBaseline(path: string, metrics: readonly string[]): Baseline {
  const raw = readFileSync(path, 'utf8');
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (err) {
    throw new Error(`Malformed baseline JSON in ${path}: ${String(err)}`);
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new Error(`Baseline ${path} must be a JSON object`);
  }
  const obj = parsed as Record<string, unknown>;
  if (typeof obj._rule !== 'string' || obj._rule.trim().length === 0) {
    throw new Error(`Baseline ${path} must have a non-empty string "_rule"`);
  }
  if (!obj.files || typeof obj.files !== 'object' || Array.isArray(obj.files)) {
    throw new Error(`Baseline ${path} must have a "files" object`);
  }

  const metricSet = new Set(metrics);
  const files = obj.files as Record<string, unknown>;
  for (const [file, counts] of Object.entries(files)) {
    if (!counts || typeof counts !== 'object' || Array.isArray(counts)) {
      throw new Error(`Baseline ${path}: entry "${file}" must be an object`);
    }
    const entries = Object.entries(counts as Record<string, unknown>);
    let total = 0;
    for (const [key, val] of entries) {
      if (!metricSet.has(key)) {
        throw new Error(`Baseline ${path}: entry "${file}" has unknown metric "${key}"`);
      }
      if (typeof val !== 'number' || !Number.isInteger(val) || val < 0) {
        throw new Error(
          `Baseline ${path}: entry "${file}".${key} must be a non-negative integer (got ${String(val)})`,
        );
      }
      total += val;
    }
    for (const metric of metrics) {
      if (!(metric in (counts as Record<string, unknown>))) {
        throw new Error(`Baseline ${path}: entry "${file}" is missing metric "${metric}"`);
      }
    }
    if (total === 0) {
      throw new Error(`Baseline ${path}: entry "${file}" has all-zero counts and must be removed`);
    }
  }

  return obj as Baseline;
}

function formatCounts(counts: Counts): string {
  const pairs = Object.entries(counts).map(([k, v]) => `"${k}": ${v}`);
  return `{${pairs.join(', ')}}`;
}

export function ratchetProblems(options: {
  baselineName: string;
  metric: string;
  what: string;
  advice: string;
  measured: Record<string, Counts>;
  baseline: Record<string, Counts>;
}): string[] {
  const { baselineName, metric, what, advice, measured, baseline } = options;
  const problems: string[] = [];

  for (const file of Object.keys(baseline).sort()) {
    if (!(file in measured)) {
      problems.push(`${file} is in ${baselineName} but the file is gone: remove its entry.`);
    }
  }

  for (const file of Object.keys(measured).sort()) {
    const currentCounts = measured[file]!;
    const current = currentCounts[metric] ?? 0;
    const allowed = baseline[file]?.[metric] ?? 0;

    if (current > allowed) {
      problems.push(
        `${file}: ${current} ${what}, the baseline allows ${allowed}. ${advice} An entry of ${baselineName} is never raised.`,
      );
    } else if (current < allowed) {
      const allZero = Object.values(currentCounts).every((v) => v === 0);
      if (allZero) {
        problems.push(
          `${file}: ${current} ${what}, the baseline says ${allowed}. Remove the entry "${file}": its counts are all 0.`,
        );
      } else {
        problems.push(
          `${file}: ${current} ${what}, the baseline says ${allowed}. Lower the entry in this change: "${file}": ${formatCounts(currentCounts)}`,
        );
      }
    }
  }

  return problems;
}
