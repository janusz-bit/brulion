import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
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
});
