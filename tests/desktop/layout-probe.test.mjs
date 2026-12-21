// SPDX-License-Identifier: MIT
//
// The layout-health probe in the real desktop app (docs/TAURI.md "Layout-health probe"): `app
// state` carries `layoutHealth` with the probe's measurements, its thresholds are DESIGN.md's, the
// focus-return tracker is running, and an overlay that closes with Escape hands the focus back.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

test('app state carries the layout probe: measured text, DESIGN.md thresholds, focus tracking', async (t) => {
  const app = await session.app();
  await app.idle();
  const { layoutHealth: health } = await app.state();

  assert.ok(health, 'state has layoutHealth');
  assert.deepEqual(
    [health.thresholds.textContrast, health.thresholds.largeTextContrast, health.thresholds.touchTargetPx],
    [4.5, 3, 44],
    "the probe's thresholds are DESIGN.md's",
  );
  assert.ok(health.checks.contrast.scanned > 0, 'the contrast check measured text');
  assert.ok(
    health.checks.contrast.unmeasured < health.checks.contrast.scanned,
    `most text had a measurable background: ${JSON.stringify(health.checks.contrast)}`,
  );
  assert.equal(health.checks.focusReturn.tracking, true, 'the first request started the focus tracker');
  assert.ok(Array.isArray(health.findings));
  assert.ok(health.probeMs >= 0 && health.probeMs < 1000, `the probe is cheap: ${health.probeMs} ms`);
  t.diagnostic(`layoutHealth: probeMs=${health.probeMs}, ${JSON.stringify(health.checks)}`);
});

test('the command palette hands the focus back when Escape closes it', async () => {
  const app = await session.app();
  await app.idle();
  await app.state(); // starts the tracker, if nothing has yet
  const before = (await app.state()).layoutHealth.checks.focusReturn;

  await app.key('Ctrl+K');
  await until(async () => (await app.state()).openPopups.some((p) => p.type === 'dialog'), 'the palette opens');
  await app.key('Escape');
  await until(async () => (await app.state()).openPopups.length === 0, 'the palette closes');
  await new Promise((resolve) => setTimeout(resolve, 600));

  const after = (await app.state()).layoutHealth;
  const lost = after.findings.filter((f) => f.kind === 'focus-lost');
  assert.deepEqual(lost, [], `the focus did not come back after the palette closed: ${JSON.stringify(lost)}`);
  assert.ok(after.checks.focusReturn.closes > before.closes, 'the tracker saw the palette close');
});
