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

test('phone width: a target a scroll brings into view is judged there, one that is too small at any place', async () => {
  // Low enough for the introduction's accent colours to start under its sticky footer.
  const app = await session.restart(['--size', '412x560']);
  await app.waitFor({ objectName: 'mobile-pill' });
  await app.control.call('command', { id: 'intro-open' });
  await app.waitFor({ objectName: 'intro-view' });
  await app.click({ objectName: 'intro-next-btn' });
  await app.waitFor({ objectName: 'intro-accent-coral' });
  await app.idle();

  /** Scrolls the colours' middles to `px` above the footer: what the probe says about them there. */
  const readAbove = async (px) => {
    const [footer] = await app.find({ type: 'footer' });
    const [{ geometry }] = await app.find({ objectName: 'intro-accent-coral', visibleOnly: false });
    const dy = Math.round(geometry.y + geometry.height / 2 - (footer.geometry.y - px));
    if (dy !== 0) {
      await app.control.call('scroll', { x: 200, y: 200, dy });
      await app.idle();
    }
    const { checks, findings } = (await app.state()).layoutHealth;
    const colours = (list) =>
      list.flatMap(({ objectName }) => /^intro-accent-(.+)$/.exec(objectName)?.[1] ?? []);
    return {
      small: colours(findings.filter((f) => f.kind === 'target-size')),
      byArea: colours(checks.targets.byArea),
      cut: colours(checks.targets.cut),
    };
  };
  const all = ['coral', 'red', 'blue', 'green', 'teal', 'violet', 'graphite'];
  assert.deepEqual(await readAbove(10), { small: [], byArea: [], cut: all }, 'half under the footer');
  assert.deepEqual(await readAbove(100), { small: [], byArea: all, cut: [] }, 'clear of the footer');

  // The first colour's finger area made too small on purpose: 40 px, not 44.
  const [coral] = await app.find({ objectName: 'intro-accent-coral' });
  await app.control.call('setProperty', {
    handle: coral.handle,
    name: '--brulion-touch-target',
    value: '40px',
  });
  const others = all.slice(1);
  assert.deepEqual(await readAbove(100), { small: ['coral'], byArea: others, cut: [] }, '40 px, in view');
  assert.deepEqual(await readAbove(10), { small: ['coral'], byArea: [], cut: others }, '40 px, half under');
});
