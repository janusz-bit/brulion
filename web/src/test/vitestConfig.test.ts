import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { InlineConfig } from 'vitest/node';

function resolveWebRoot(): string {
  const cwd = process.cwd();
  if (existsSync(resolve(cwd, 'vitest.config.ts'))) {
    return cwd;
  }
  return resolve(cwd, 'web');
}

function findVitestMaxWorkersOverrides(workflowYaml: string): string[] {
  const logicalLines = workflowYaml
    .replace(/\\\r?\n/g, ' ')
    .split(/\r?\n/)
    .map((line) => line.replace(/^\s*#.*$/, ''));
  const overrides: string[] = [];

  for (const line of logicalLines) {
    if (!/\bvitest\b/.test(line)) continue;
    const stripped = line.replace(/\s+#.*$/, '');
    const flagMatches = stripped.matchAll(/--max-?[Ww]orkers(?:=(\S+)|\s+([^\s-]\S*))?/g);
    for (const match of flagMatches) {
      const value = match[1] ?? match[2];
      overrides.push(value ? value.replace(/^['"]|['"]$/g, '') : '<missing>');
    }
  }

  return overrides;
}

function isWithinCiWorkerBound(rawValue: string): boolean {
  if (/^\d+$/.test(rawValue)) {
    const count = Number(rawValue);
    return count >= 1 && count <= 2;
  }
  const percentMatch = /^(\d+(?:\.\d+)?)%$/.exec(rawValue);
  if (percentMatch) {
    const percent = Number(percentMatch[1]);
    return percent > 0 && percent <= 50;
  }
  return false;
}

function loadVitestTestConfig(ciEnv: string | undefined): InlineConfig {
  const webRoot = resolveWebRoot();
  const env: NodeJS.ProcessEnv = { ...process.env };
  if (ciEnv === undefined) {
    delete env.CI;
  } else {
    env.CI = ciEnv;
  }

  const script = [
    'import { loadConfigFromFile } from "vite";',
    'const loaded = await loadConfigFromFile({ command: "serve", mode: "test" }, "vitest.config.ts");',
    'if (!loaded) throw new Error("Failed to load vitest.config.ts");',
    'process.stdout.write(JSON.stringify(loaded.config.test ?? {}));',
  ].join(' ');

  const stdout = execFileSync(process.execPath, ['--input-type=module', '-e', script], {
    cwd: webRoot,
    env,
    encoding: 'utf8',
  });
  return JSON.parse(stdout) as InlineConfig;
}

describe('web/vitest.config.ts CI stability defaults', () => {
  it('configures global testTimeout and hookTimeout >= 15_000 ms for full-<App /> jsdom tests', () => {
    const testConfig = loadVitestTestConfig(undefined);
    expect(testConfig.testTimeout).toBeDefined();
    expect(testConfig.testTimeout).toBeGreaterThanOrEqual(15_000);
    expect(testConfig.hookTimeout).toBeDefined();
    expect(testConfig.hookTimeout).toBeGreaterThanOrEqual(15_000);
  });

  it('applies a default runtime timeout >= 15_000 ms to tests without a per-test override', ({
    task,
  }) => {
    expect(task.timeout).toBeGreaterThanOrEqual(15_000);
  });

  it('bounds maxWorkers both locally and under CI so 2-4 vCPU runners do not oversubscribe jsdom workers', () => {
    const localConfig = loadVitestTestConfig(undefined);
    expect(localConfig.maxWorkers).toBe(2);

    const ciConfig = loadVitestTestConfig('true');
    expect(ciConfig.maxWorkers).toBe('50%');
  });

  it('does not override vitest.config.ts maxWorkers above 2 (or 50%) in .github/workflows/web.yml', () => {
    const workflowPath = resolve(resolveWebRoot(), '..', '.github', 'workflows', 'web.yml');
    const workflowYaml = readFileSync(workflowPath, 'utf8');
    const overrides = findVitestMaxWorkersOverrides(workflowYaml);

    const offending = overrides.filter((value) => !isWithinCiWorkerBound(value));
    expect(
      offending,
      `.github/workflows/web.yml must honor vitest.config.ts's CI maxWorkers cap (<= 2 or <= 50%), found: ${offending.join(', ')}`,
    ).toEqual([]);
  });

  it('rejects out-of-bounds --maxWorkers overrides in workflow command parsing', () => {
    expect(
      findVitestMaxWorkersOverrides(
        'run: npx vitest run --maxWorkers=4 --shard=${{ matrix.shard }}/3',
      ),
    ).toEqual(['4']);
    expect(findVitestMaxWorkersOverrides('run: npx vitest run --max-workers 3')).toEqual(['3']);
    expect(findVitestMaxWorkersOverrides('run: npx vitest run --maxWorkers=75%')).toEqual(['75%']);
    expect(findVitestMaxWorkersOverrides('run: npx vitest run --maxWorkers')).toEqual(['<missing>']);
    expect(findVitestMaxWorkersOverrides('run: npx vitest run --maxWorkers=2')).toEqual(['2']);
    expect(findVitestMaxWorkersOverrides('run: npx vitest run --shard=${{ matrix.shard }}/4')).toEqual(
      [],
    );
    expect(isWithinCiWorkerBound('2')).toBe(true);
    expect(isWithinCiWorkerBound('50%')).toBe(true);
    expect(isWithinCiWorkerBound('4')).toBe(false);
    expect(isWithinCiWorkerBound('75%')).toBe(false);
    expect(isWithinCiWorkerBound('${{ matrix.workers }}')).toBe(false);
    expect(isWithinCiWorkerBound('<missing>')).toBe(false);
  });
});
