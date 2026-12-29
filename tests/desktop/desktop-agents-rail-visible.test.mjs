// SPDX-License-Identifier: MIT
//
// Desktop Agents layout (2026-12-29 decision in docs/DECISIONS.md):
// - On desktop (>= 900 px, outside Focus mode), the outer left navigation Rail stays visible,
//   unfolded, and interactive side by side with `agents-unified-sidebar`.
// - Folding/unfolding the Agents sidebar collapses/expands only `agents-unified-sidebar` without
//   hiding or shifting the desktop Rail.
// - Clicking Journal / Calendar directly inside the desktop Rail navigates out of Agents.
// - Checks 900×800, 1200×800, and 1440×900 (including with Changes diff panel and Terminal dock
//   open) for zero horizontal overflow in `layoutHealth`.
import assert from 'node:assert/strict';
import { after, afterEach, test } from 'node:test';
import { useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

async function openAgents(app) {
  await app.control.call('navigate', { route: 'agents' });
  await app.waitFor({ route: 'agents' }, 20_000);
  await app.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
  await app.idle();
}

async function getRailAndSidebar(app) {
  const [slot] = await app.find({ objectName: 'desktop-rail-slot' });
  const [rail] = await app.find({ objectName: 'desktop-rail' });
  const [sidebar] = await app.find({ objectName: 'agents-unified-sidebar' });
  assert.ok(slot, 'desktop-rail-slot is visible in Agents mode');
  assert.ok(rail, 'desktop-rail is visible in Agents mode');
  assert.ok(sidebar, 'agents-unified-sidebar is visible in Agents mode');
  return { slot, rail, sidebar };
}

async function clickRailButton(app, text) {
  const within = await app.handleOf('desktop-rail');
  const [btn] = await app.find({ type: 'button', text, exact: true, within });
  assert.ok(btn, `expected rail button "${text}" inside desktop-rail`);
  await app.click({ handle: btn.handle });
}

test('desktop 1200×800: rail stays visible beside Agents sidebar, fold affects only sidebar, and Journal/Calendar jump directly', async () => {
  const app = await session.app();
  await openAgents(app);

  const { slot, rail, sidebar } = await getRailAndSidebar(app);
  assert.ok(rail.geometry.width >= 50, `expected unfolded desktop rail, got ${JSON.stringify(rail.geometry)}`);
  assert.ok(
    slot.geometry.width >= 50 && slot.geometry.x + slot.geometry.width <= sidebar.geometry.x + 2,
    `rail slot (${JSON.stringify(slot.geometry)}) and sidebar (${JSON.stringify(sidebar.geometry)}) should sit side by side`,
  );

  // Folding the Agents sidebar collapses only the sidebar; the rail keeps its exact position/width.
  await app.click({ objectName: 'agents-fold-sidebar-btn' });
  await app.waitFor({ objectName: 'agents-unified-sidebar', gone: true });
  await app.idle();

  const [railFolded] = await app.find({ objectName: 'desktop-rail' });
  assert.ok(railFolded, 'desktop-rail remains visible while Agents sidebar is folded');
  assert.equal(railFolded.geometry.x, rail.geometry.x, 'rail x must not shift when sidebar folds');
  assert.equal(railFolded.geometry.width, rail.geometry.width, 'rail width must not change when sidebar folds');

  // Unfolding restores the sidebar next to the rail.
  await app.click({ objectName: 'agents-unfold-sidebar-btn' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' });
  await app.idle();

  // Direct jump to Calendar from the desktop rail (Polish setup label: Kalendarz).
  await clickRailButton(app, 'Kalendarz');
  await app.waitFor({ route: 'calendar' }, 15_000);

  // Projects route also keeps desktop-rail visible alongside agents-unified-sidebar.
  // Note: the pointer may still rest over desktop-rail after clicking Kalendarz, keeping the
  // hover-expanded rail overlay open (width ~212 px), so compare the fixed layout slot against
  // the sidebar's left edge.
  await app.control.call('navigate', { route: 'projects' });
  await app.waitFor({ objectName: 'agents-unified-sidebar' }, 20_000);
  await app.idle();
  const projectsLayout = await getRailAndSidebar(app);
  assert.ok(
    projectsLayout.rail.geometry.width >= 50 &&
      projectsLayout.slot.geometry.width >= 50 &&
      projectsLayout.slot.geometry.x + projectsLayout.slot.geometry.width <=
        projectsLayout.sidebar.geometry.x + 2,
    `projects: rail slot ${JSON.stringify(projectsLayout.slot.geometry)} (rail ${JSON.stringify(projectsLayout.rail.geometry)}) vs sidebar ${JSON.stringify(projectsLayout.sidebar.geometry)}`,
  );

  // Direct jump to Journal (Dziennik) from the desktop rail.
  await clickRailButton(app, 'Dziennik');
  await app.waitFor({ route: 'journal' }, 15_000);
});

test('desktop widths 900×800, 1200×800, and 1440×900: rail + sidebar + diff/terminal docks have zero horizontal overflow', async () => {
  for (const size of ['900x800', '1200x800', '1440x900']) {
    const app = await session.restart(['--size', size]);
    const { window: win } = await app.state();
    await openAgents(app);

    if (win.width >= 900) {
      const { slot, rail, sidebar } = await getRailAndSidebar(app);
      assert.ok(
        rail.geometry.width >= 50 &&
          slot.geometry.width >= 50 &&
          slot.geometry.x + slot.geometry.width <= sidebar.geometry.x + 2,
        `${size} (${win.width}×${win.height}): rail slot ${JSON.stringify(slot.geometry)} (rail ${JSON.stringify(rail.geometry)}) vs sidebar ${JSON.stringify(sidebar.geometry)}`,
      );
    }

    const baseState = await app.state();
    assert.equal(
      baseState.layoutHealth.overflow,
      false,
      `${size} (${win.width}×${win.height}) base overflow: ${JSON.stringify(baseState.layoutHealth.overflowing)}`,
    );

    if (await app.exists({ objectName: 'agents-toggle-diff' })) {
      await app.click({ objectName: 'agents-toggle-diff' });
      await app.idle();
      const diffState = await app.state();
      assert.equal(
        diffState.layoutHealth.overflow,
        false,
        `${size} (${win.width}×${win.height}) diff open overflow: ${JSON.stringify(diffState.layoutHealth.overflowing)}`,
      );
      await app.click({ objectName: 'agents-toggle-diff' });
      await app.idle();
    }

    if (await app.exists({ objectName: 'agents-toggle-terminal' })) {
      await app.click({ objectName: 'agents-toggle-terminal' });
      await app.idle();
      const termState = await app.state();
      assert.equal(
        termState.layoutHealth.overflow,
        false,
        `${size} (${win.width}×${win.height}) terminal open overflow: ${JSON.stringify(termState.layoutHealth.overflowing)}`,
      );
      await app.click({ objectName: 'agents-toggle-terminal' });
      await app.idle();
    }
  }
});
