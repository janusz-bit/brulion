// SPDX-License-Identifier: MIT
//
// Unit tests for hover-toolbar, dropdown, popover, and context-menu QA helpers:
//   - `evaluatePopupHealth` viewport clipping, bottom/right edge flip, and obscured-action checks
//   - `verifyDesktopPopup` end-to-end contract against mock desktop remote-control apps
//   - `menus` domain filtering, runtime coverage tracking, and CLI `--plan --domain menus`

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  evaluateCoverage,
  evaluatePopupHealth,
  filterSurfaceEntries,
  loadSurfaceManifest,
  renderCoverageReportMarkdown,
  renderQaPlanMarkdown,
} from '../lib/mobile-qa.mjs';
import { verifyDesktopPopup } from '../../desktop/lib/sweep.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const DESKTOP_CLI = path.join(ROOT, 'scripts/desktop-qa-sweep.mjs');
const MOBILE_CLI = path.join(ROOT, 'scripts/mobile-qa-sweep.mjs');

test('evaluatePopupHealth passes for clean in-viewport menu with non-obscured actions and bottom-edge flip', () => {
  const res = evaluatePopupHealth({
    objectName: 'block-menu',
    rect: { x: 400, y: 510, width: 220, height: 240 },
    viewport: { width: 1200, height: 800 },
    anchorRect: { x: 410, y: 760, width: 24, height: 24 },
    placement: 'above',
    items: [
      { objectName: 'block-menu-copy', text: 'Kopiuj żółć ąćęłńóśźż', visible: true, onScreen: true },
      { objectName: 'block-menu-delete', text: 'Usuń blok', visible: true, onScreen: true },
    ],
  });

  assert.equal(res.ok, true, `unexpected issues: ${res.issues.join('; ')}`);
  assert.deepEqual(res.clippedEdges, []);
  assert.deepEqual(res.obscuredItems, []);
  assert.equal(res.flippedVertical, true);
  assert.equal(res.actionableCount, 2);
});

test('evaluatePopupHealth detects viewport clipping on all edges, failed bottom flip, and obscured menu items', () => {
  const clipped = evaluatePopupHealth({
    objectName: 'page-desktop-more-menu',
    rect: { x: 1050, y: 690, width: 240, height: 180 },
    viewport: { width: 1200, height: 800 },
    anchorRect: { x: 1160, y: 660, width: 28, height: 28 },
    placement: 'below',
    items: [
      { objectName: 'page-insert-image-btn', text: 'Wstaw obraz', visible: true, onScreen: true, obscured: true },
      { objectName: 'page-drawing-btn', text: 'Rysunek', visible: true, onScreen: true, obscured: false },
    ],
  });

  assert.equal(clipped.ok, false);
  assert.deepEqual(clipped.clippedEdges, ['right', 'bottom']);
  assert.deepEqual(clipped.obscuredItems, ['page-insert-image-btn']);
  assert.ok(clipped.issues.some((i) => i.includes('clipped')));
  assert.ok(clipped.issues.some((i) => i.includes('obscured')));

  const topLeft = evaluatePopupHealth({
    objectName: 'pagetree-context-menu',
    rect: { x: -12, y: -6, width: 200, height: 120 },
    viewport: { width: 1200, height: 800 },
    items: [{ objectName: 'pagetree-ctx-rename', text: 'Zmień nazwę', visible: true, onScreen: true }],
  });
  assert.equal(topLeft.ok, false);
  assert.deepEqual(topLeft.clippedEdges, ['left', 'top']);

  const collapsed = evaluatePopupHealth({
    objectName: 'empty-popover',
    rect: { x: 100, y: 100, width: 0, height: 0 },
    viewport: { width: 1200, height: 800 },
    items: [],
  });
  assert.equal(collapsed.ok, false);
  assert.ok(collapsed.issues.some((i) => i.includes('collapsed')));
});

test('evaluatePopupHealth allows tooltips with zero interactive items when requireActionableItems is false', () => {
  const tip = evaluatePopupHealth({
    objectName: 'shell-rail-focus-tip',
    rect: { x: 64, y: 120, width: 110, height: 28 },
    viewport: { width: 1200, height: 800 },
    items: [],
    requireActionableItems: false,
  });
  assert.equal(tip.ok, true, `unexpected tooltip issues: ${tip.issues.join('; ')}`);
  assert.equal(tip.actionableCount, 0);
});

test('manifest exposes menus domain for both desktop and mobile platforms and evaluates coverage', async () => {
  const manifest = await loadSurfaceManifest();

  const desktopMenus = filterSurfaceEntries(manifest, { domain: 'menus', platform: 'desktop' });
  const desktopIds = desktopMenus.menus.map((m) => m.id);
  for (const required of [
    'image-embed-toolbar',
    'rail-hover-tooltips',
    'block-context-menu',
    'slash-command-menu',
    'page-more-menu',
    'journal-jump-popover',
    'tasks-filter-sort-panel',
    'task-status-menu',
    'calendar-add-event-popover',
    'bases-columns-popover',
    'allpages-sort-filter-controls',
    'pagetree-context-menu',
    'table-column-popover',
  ]) {
    assert.ok(desktopIds.includes(required), `missing desktop menu surface: ${required}`);
  }
  assert.equal(desktopIds.includes('page-mobile-actions-sheet'), false);

  const mobileMenus = filterSurfaceEntries(manifest, { domain: 'menus', platform: 'android' });
  const mobileIds = mobileMenus.menus.map((m) => m.id);
  for (const required of [
    'block-context-menu',
    'slash-command-menu',
    'page-mobile-actions-sheet',
    'journal-jump-popover',
    'tasks-filter-sort-panel',
    'calendar-add-event-popover',
    'bases-columns-popover',
    'allpages-sort-filter-controls',
    'image-embed-toolbar',
    'table-column-popover',
  ]) {
    assert.ok(mobileIds.includes(required), `missing mobile menu surface: ${required}`);
  }
  assert.equal(mobileIds.includes('pagetree-context-menu'), false);
  assert.equal(mobileIds.includes('rail-hover-tooltips'), false);

  const report = evaluateCoverage(
    manifest,
    { menus: ['image-embed-toolbar', 'block-context-menu'] },
    {
      domain: 'menus',
      platform: 'desktop',
      probeResults: [
        { bucket: 'menus', id: 'page-more-menu', status: 'BUG', note: 'clipped right edge' },
      ],
    },
  );
  const byId = new Map(report.buckets.menus.entries.map((e) => [e.id, e]));
  assert.equal(byId.get('image-embed-toolbar')?.status, 'PASS');
  assert.equal(byId.get('block-context-menu')?.status, 'PASS');
  assert.equal(byId.get('page-more-menu')?.status, 'BUG');
  assert.equal(byId.get('slash-command-menu')?.status, 'MISSING');
  assert.ok(report.totals.autoMissing > 0);

  const md = renderCoverageReportMarkdown(report);
  assert.match(md, /Hover controls, dropdowns, popovers & context menus/);
  assert.match(md, /`menus\/slash-command-menu`/);

  const planMd = renderQaPlanMarkdown(manifest, { domain: 'menus', platform: 'desktop' });
  assert.match(planMd, /# Brulion Desktop QA Plan \(menus · desktop\)/);
  assert.match(planMd, /`image-embed-toolbar`/);

  const desktopPlan = execFileSync(process.execPath, [DESKTOP_CLI, '--plan', '--domain', 'menus'], {
    encoding: 'utf8',
  });
  assert.match(desktopPlan, /`pagetree-context-menu`/);

  const mobilePlan = execFileSync(process.execPath, [MOBILE_CLI, '--plan', '--domain', 'menus'], {
    encoding: 'utf8',
  });
  assert.match(mobilePlan, /`page-mobile-actions-sheet`/);
});

test('verifyDesktopPopup passes on clean open+Escape cycle and fails on clipping, obscured item, or stuck popup', async () => {
  function makeMockApp({ rect, items, dismissesOnEscape = true, clippedPopups = [] }) {
    let open = false;
    return {
      control: {
        call: async (method) => {
          if (method === 'inspect') {
            return { root: { properties: { attributes: { 'data-placement': 'below' } } } };
          }
          return {};
        },
      },
      state: async () => ({
        window: { width: 1200, height: 800 },
        openPopups: open ? [{ objectName: 'test-menu', type: 'menu', handle: 'h1', text: 'Menu' }] : [],
        layoutHealth: {
          scrollWidth: 1200,
          clientWidth: 1200,
          overflow: false,
          renderError: null,
          bodyLength: 100,
          popups: [],
          clippedPopups,
        },
      }),
      find: async (selector) => {
        if (!open) return [];
        if (selector.objectName === 'test-menu') {
          return [{ handle: 'h1', objectName: 'test-menu', type: 'menu', geometry: rect, visible: true, onScreen: true }];
        }
        if (selector.within === 'h1') {
          return items;
        }
        return [];
      },
      waitFor: async (cond) => {
        if (cond.gone && open) throw new Error('popup stayed open');
        if (!cond.gone && !open) throw new Error('popup never opened');
        return {};
      },
      key: async (seq) => {
        if (seq === 'Escape' && dismissesOnEscape) open = false;
      },
      click: async () => {},
      idle: async () => {},
      openMenu() {
        open = true;
      },
    };
  }

  // 1. Healthy popup passes.
  const goodApp = makeMockApp({
    rect: { x: 200, y: 150, width: 220, height: 140 },
    items: [{ handle: 'h2', objectName: 'item-1', text: 'Akcja żółć', visible: true, onScreen: true }],
  });
  const goodRes = await verifyDesktopPopup(goodApp, {
    id: 'test-menu',
    openFn: async () => goodApp.openMenu(),
    popupSelector: { objectName: 'test-menu' },
  });
  assert.equal(goodRes.ok, true, `expected PASS, got issues: ${goodRes.issues.join('; ')}`);

  // 2. Clipped & obscured popup fails.
  const clippedApp = makeMockApp({
    rect: { x: 1050, y: 700, width: 220, height: 150 },
    items: [{ handle: 'h2', objectName: 'item-1', text: 'Akcja', visible: true, onScreen: true, obscured: true }],
  });
  const clippedRes = await verifyDesktopPopup(clippedApp, {
    id: 'test-menu',
    openFn: async () => clippedApp.openMenu(),
    popupSelector: { objectName: 'test-menu' },
  });
  assert.equal(clippedRes.ok, false);
  assert.ok(clippedRes.issues.some((i) => i.includes('clipped')));
  assert.ok(clippedRes.issues.some((i) => i.includes('obscured')));

  // 3. Popup that refuses to close on Escape fails.
  const stuckApp = makeMockApp({
    rect: { x: 200, y: 150, width: 220, height: 140 },
    items: [{ handle: 'h2', objectName: 'item-1', text: 'Akcja', visible: true, onScreen: true }],
    dismissesOnEscape: false,
  });
  const stuckRes = await verifyDesktopPopup(stuckApp, {
    id: 'test-menu',
    openFn: async () => stuckApp.openMenu(),
    popupSelector: { objectName: 'test-menu' },
  });
  assert.equal(stuckRes.ok, false);
  assert.ok(stuckRes.issues.some((i) => /Escape|stayed open/i.test(i)));

  // 4. escape+outside passes popup geometry to outsideClickFn so clicks land outside right-anchored menus.
  let receivedRect = null;
  const outsideApp = makeMockApp({
    rect: { x: 920, y: 80, width: 240, height: 320 },
    items: [{ handle: 'h2', objectName: 'item-1', text: 'Akcja', visible: true, onScreen: true }],
  });
  const outsideRes = await verifyDesktopPopup(outsideApp, {
    id: 'test-menu',
    openFn: async () => outsideApp.openMenu(),
    popupSelector: { objectName: 'test-menu' },
    dismissMode: 'escape+outside',
    outsideClickFn: async (rect) => {
      receivedRect = rect;
      await outsideApp.key('Escape');
    },
  });
  assert.equal(outsideRes.ok, true, `unexpected escape+outside issues: ${outsideRes.issues.join('; ')}`);
  assert.deepEqual(receivedRect, { x: 920, y: 80, width: 240, height: 320 });
});
