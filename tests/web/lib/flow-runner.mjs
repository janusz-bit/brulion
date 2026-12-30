// SPDX-License-Identifier: MIT
//
// Warm-tab parallel Playwright/Chromium runner for declarative `flow-spec.v1` JSON UI flows
// (`docs/UI-FLOW-SPEC.md` §4.3–§4.4).
//
// - Reuses one compiled `brulion_wasm_bg.wasm` tab per worker (separate pools for desktop vs
//   mobile viewport classes so `hasTouch`, `isMobile`, `data-mobile-shell="true"`, and 44 px touch
//   target probing are genuine).
// - Resets between flows via F1's opt-in `window.__BRULION_FLOW_HARNESS__.resetForFlow(...)` with
//   zero `page.goto()` reloads across flows.
// - Evaluates universal per-step invariants via `flow-gates.mjs`: zero `jsErrorLog`/console/page
//   errors, clean `collectLayoutHealth()` against `tests/android/layout-health-allow.json`, zero
//   `[object Object]` or raw placeholder leaks, step/Long Task latency budgets, optional `MemFs`
//   vault file assertions, and live `window.__BRULION_QA_COVERAGE__` accumulation.

import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import {
  DEFAULT_FLOW_FIXED_NOW_MS,
  FLOW_FIXTURE_IDS,
  buildFlowSnapshotJson,
} from './flow-fixtures.mjs';
import {
  DEFAULT_MAX_LONG_TASK_MS,
  DEFAULT_MAX_STEP_MS,
  VALID_FLOW_DOMAINS,
  applyAppearanceToSnapshotJson,
  loadAndValidateFlowSpecs,
  parseViewport,
} from './flow-spec.mjs';
import {
  evaluateStepGates,
  evaluateVaultFileGate,
  formatFlowReportMarkdown,
  resolveFlowRunnerWorkers,
  summarizeBrowserCoverage,
  summarizeTimings,
} from './flow-gates.mjs';
import {
  DEFAULT_RING_BUFFER_SIZE,
  FrameRingBuffer,
  buildFrameKey,
  compareCapturedFrames,
  formatFrameOverlayLabel,
  formatStepTarget,
  parseFramesMode,
  writeFilmstripReport,
  writeLabeledFrame,
} from './flow-filmstrip.mjs';
import { createLayoutTracker, loadLayoutAllowList } from '../../android/lib/layout-health.mjs';
import { loadSurfaceManifest } from '../../android/lib/mobile-qa.mjs';

const OPEN_MENU_NAMES = ['Otwórz menu nawigacji', 'Open navigation drawer', 'Navigation öffnen'];

const USER_TEXT_EXCLUDE_SELECTOR =
  '[contenteditable], textarea, pre, code, kbd, [data-block-id], .block-text, [data-user-text], script, style, noscript, template, title';

const KEY_ALIASES = Object.freeze({
  Ctrl: 'Control',
  Cmd: 'Meta',
  Esc: 'Escape',
  Return: 'Enter',
});

function normalizeKeySequence(seq) {
  return String(seq)
    .split('+')
    .map((part) => KEY_ALIASES[part.trim()] ?? part.trim())
    .join('+');
}

function resolveLocator(page, step) {
  let loc;
  if (step.selector) {
    loc = page.locator(step.selector);
  } else if (step.objectName) {
    loc = page.getByTestId(step.objectName);
  } else if (step.type) {
    loc = step.label
      ? page.getByRole(step.type, { name: step.label })
      : page.getByRole(step.type);
  } else if (step.label) {
    loc = page.getByText(step.label);
  } else {
    throw new Error(`Step '${step.action}' has no selector`);
  }
  if (step.selector && step.label) {
    loc = loc.filter({ hasText: step.label });
  }
  if (typeof step.index === 'number') {
    loc = loc.nth(step.index);
  } else {
    loc = loc.first();
  }
  return loc;
}

async function waitForNextFrame(page) {
  await page.evaluate(
    () =>
      new Promise((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(resolve));
      }),
  );
}

async function navigateToDestination(page, isMobile, to, manifestDestinations) {
  const maintenanceModal = page.getByTestId('vault-maintenance-modal');
  if ((await maintenanceModal.count()) > 0) {
    await page.keyboard.press('Escape');
    await maintenanceModal.waitFor({ state: 'detached', timeout: 5_000 });
  }

  if (!isMobile) {
    const railSlot = page.getByTestId('desktop-rail-slot');
    const railFolded =
      (await railSlot.count()) > 0 && (await railSlot.getAttribute('data-folded')) === 'true';
    if (railFolded) {
      if (to !== 'agents') {
        await page.getByTestId('agents-destination-switcher').click();
        const menu = page.getByTestId('agents-destination-menu');
        await menu.waitFor({ state: 'visible', timeout: 5_000 });
        await menu.getByTestId(`agents-destination-${to}`).click();
      }
    } else {
      const btn =
        to === 'settings'
          ? page
              .locator('[data-testid="desktop-rail"]')
              .locator(
                '[data-destination="settings"], button[aria-label="Ustawienia"], button[aria-label="Settings"], button[aria-label="Einstellungen"]',
              )
              .first()
          : page.locator(`[data-testid="desktop-rail"] [data-destination="${to}"]`).first();
      await btn.scrollIntoViewIfNeeded();
      await btn.click();
    }
  } else {
    const pillBtn = page.locator(`[data-testid="mobile-pill"] [data-destination="${to}"]`).first();
    if ((await pillBtn.count()) > 0 && (await pillBtn.isVisible())) {
      await pillBtn.click();
    } else {
      const avatarBtn = page.getByTestId('mobile-avatar-btn');
      if ((await avatarBtn.count()) > 0 && (await avatarBtn.isVisible())) {
        await avatarBtn.click();
      } else {
        await page.getByTestId('mobile-overflow-btn').click();
        const menu = page.getByTestId('mobile-overflow-menu');
        await menu.waitFor({ state: 'visible', timeout: 5_000 });
        const namePattern = new RegExp(OPEN_MENU_NAMES.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|'));
        await menu.getByRole('menuitem', { name: namePattern }).click();
      }
      const drawer = page.getByTestId('mobile-drawer');
      await drawer.waitFor({ state: 'visible', timeout: 5_000 });
      if (to === 'settings') {
        await drawer.getByTestId('mobile-drawer-settings-btn').click();
      } else {
        const destBtn = drawer.locator(`[data-destination="${to}"]`).first();
        await destBtn.scrollIntoViewIfNeeded();
        await destBtn.click();
      }
      await drawer.waitFor({ state: 'detached', timeout: 5_000 });
    }
  }

  const destMeta = manifestDestinations.get(to);
  if (destMeta?.testid && to !== 'page' && to !== 'pdf') {
    await page.getByTestId(destMeta.testid).first().waitFor({ state: 'visible', timeout: 10_000 });
  }
  await waitForNextFrame(page);
}

async function openSettingsSection(page, isMobile, section, manifestDestinations) {
  const settingsView = page.getByTestId('settings-view');
  if ((await settingsView.count()) === 0 || !(await settingsView.isVisible())) {
    await navigateToDestination(page, isMobile, 'settings', manifestDestinations);
  }
  const navBtn = page.getByTestId(`settings-nav-${section}`);
  if (!(await navBtn.isVisible().catch(() => false))) {
    const backCrumb = page.getByTestId('mobile-settings-back-crumb');
    if ((await backCrumb.count()) > 0 && (await backCrumb.isVisible())) {
      await backCrumb.click();
    }
  }
  await navBtn.waitFor({ state: 'visible', timeout: 5_000 });
  await navBtn.scrollIntoViewIfNeeded();
  await navBtn.click();
  await waitForNextFrame(page);
}

async function applyBorderlessSheetViaUi(page, isMobile, desired, manifestDestinations) {
  const current = await page.evaluate(
    () => document.documentElement.dataset.borderlessSheet !== 'false',
  );
  if (current === desired) return;
  await openSettingsSection(page, isMobile, 'appearance', manifestDestinations);
  const toggle = page.getByTestId('settings-borderless-sheet-toggle');
  await toggle.waitFor({ state: 'visible', timeout: 5_000 });
  const checked = (await toggle.getAttribute('aria-checked')) === 'true';
  if (checked !== desired) {
    await toggle.click();
    await waitForNextFrame(page);
  }
  await navigateToDestination(page, isMobile, 'journal', manifestDestinations);
}

async function executeStepAction(page, step, { isMobile, manifestDestinations, frameCheckpoints, flowId, stepIndex }) {
  switch (step.action) {
    case 'navigate': {
      await navigateToDestination(page, isMobile, step.to, manifestDestinations);
      if (step.to === 'settings' && step.section) {
        await openSettingsSection(page, isMobile, step.section, manifestDestinations);
      }
      return { destination: step.to };
    }
    case 'openSettingsSection': {
      await openSettingsSection(page, isMobile, step.section, manifestDestinations);
      return { destination: 'settings', settingsSection: step.section };
    }
    case 'click': {
      const loc = resolveLocator(page, step);
      await loc.scrollIntoViewIfNeeded();
      await loc.click({ timeout: 10_000 });
      await waitForNextFrame(page);
      return {};
    }
    case 'doubleClick': {
      const loc = resolveLocator(page, step);
      await loc.scrollIntoViewIfNeeded();
      await loc.dblclick({ timeout: 10_000 });
      await waitForNextFrame(page);
      return {};
    }
    case 'type': {
      if (step.objectName || step.type || step.label || step.selector) {
        const loc = resolveLocator(page, step);
        await loc.scrollIntoViewIfNeeded();
        if (step.clear !== false) {
          await loc.fill(step.text, { timeout: 10_000 });
        } else {
          await loc.click({ timeout: 10_000 });
          await page.keyboard.type(step.text);
        }
      } else {
        await page.keyboard.type(step.text);
      }
      await waitForNextFrame(page);
      return {};
    }
    case 'paste': {
      if (step.objectName || step.type || step.label || step.selector) {
        const loc = resolveLocator(page, step);
        await loc.click({ timeout: 10_000 });
      }
      await page.keyboard.insertText(step.text);
      await waitForNextFrame(page);
      return {};
    }
    case 'key': {
      await page.keyboard.press(normalizeKeySequence(step.sequence));
      await waitForNextFrame(page);
      return {};
    }
    case 'scroll': {
      const amount = step.amount ?? 320;
      const dx = step.direction === 'right' ? amount : step.direction === 'left' ? -amount : 0;
      const dy = step.direction === 'down' ? amount : step.direction === 'up' ? -amount : 0;
      if (step.objectName || step.type || step.label || step.selector) {
        const loc = resolveLocator(page, step);
        await loc.evaluate(
          (el, { x, y }) => {
            el.scrollBy({ left: x, top: y, behavior: 'instant' });
          },
          { x: dx, y: dy },
        );
      } else {
        await page.evaluate(
          ({ x, y }) => {
            window.scrollBy({ left: x, top: y, behavior: 'instant' });
          },
          { x: dx, y: dy },
        );
      }
      await waitForNextFrame(page);
      return {};
    }
    case 'waitFor': {
      const timeout = step.timeoutMs ?? 10_000;
      if (step.route) {
        const start = Date.now();
        while (Date.now() - start < timeout) {
          const summary = await page.evaluate(
            () => window.__BRULION_FLOW_HARNESS__?.getStateSummary() ?? null,
          );
          if (summary?.activeDestination === step.route) return {};
          await page.waitForTimeout(50);
        }
        throw new Error(`Timed out waiting for route '${step.route}' after ${timeout} ms`);
      }
      const loc = resolveLocator(page, step);
      await loc.waitFor({ state: step.hidden ? 'hidden' : 'visible', timeout });
      return {};
    }
    case 'assertVisible': {
      const loc = resolveLocator(page, step);
      await loc.waitFor({ state: 'visible', timeout: 10_000 });
      return {};
    }
    case 'assertHidden': {
      const loc = resolveLocator(page, step);
      await loc.waitFor({ state: 'hidden', timeout: 10_000 });
      return {};
    }
    case 'assertText': {
      const loc = resolveLocator(page, step);
      await loc.waitFor({ state: 'visible', timeout: 10_000 });
      const text = await loc.innerText();
      if (step.equals !== undefined && text.trim() !== step.equals) {
        throw new Error(`assertText equals failed: got '${text.trim()}' (expected '${step.equals}')`);
      }
      if (step.contains !== undefined && !text.includes(step.contains)) {
        throw new Error(`assertText contains failed: '${step.contains}' not found in rendered text`);
      }
      if (step.notContains !== undefined && text.includes(step.notContains)) {
        throw new Error(`assertText notContains failed: unexpected '${step.notContains}' found`);
      }
      return {};
    }
    case 'assertAttribute': {
      const loc = resolveLocator(page, step);
      await loc.waitFor({ state: 'attached', timeout: 10_000 });
      const actual = await loc.getAttribute(step.name);
      if (actual !== step.value) {
        throw new Error(
          `assertAttribute '${step.name}' failed: got '${String(actual)}' (expected '${step.value}')`,
        );
      }
      return {};
    }
    case 'assertVaultFile': {
      const content = await page.evaluate((relPath) => {
        const bytes = window.__BRULION_WASM__?.readVaultFile?.(relPath);
        if (!bytes) return null;
        return new TextDecoder('utf-8').decode(bytes);
      }, step.path);
      const res = evaluateVaultFileGate({ path: step.path, content, assertion: step });
      if (!res.ok) {
        throw new Error(res.violations.join('; '));
      }
      return {};
    }
    case 'assertState': {
      const actual = await page.evaluate(() => {
        const summary = window.__BRULION_FLOW_HARNESS__?.getStateSummary() ?? null;
        const root = document.documentElement;
        return {
          language: root.getAttribute('lang') || summary?.language || null,
          theme: root.dataset.theme || (summary?.dark ? 'dark' : 'light'),
          density: root.dataset.density || null,
          borderlessSheet: root.dataset.borderlessSheet !== 'false',
          destination: summary?.activeDestination ?? null,
          hasOverlay: Boolean(
            document.querySelector('.b-modal, [role="dialog"], [role="alertdialog"]'),
          ),
        };
      });
      const checks = ['language', 'theme', 'density', 'borderlessSheet', 'destination', 'hasOverlay'];
      for (const key of checks) {
        if (step[key] !== undefined && actual[key] !== step[key]) {
          throw new Error(
            `assertState '${key}' failed: got ${JSON.stringify(actual[key])} (expected ${JSON.stringify(step[key])})`,
          );
        }
      }
      return {};
    }
    case 'setAppearance': {
      if (step.borderlessSheet !== undefined) {
        await applyBorderlessSheetViaUi(page, isMobile, step.borderlessSheet, manifestDestinations);
      }
      return {};
    }
    case 'captureFrame': {
      frameCheckpoints.push({ flowId, stepIndex, label: step.label });
      return { captureLabel: step.label };
    }
    default:
      throw new Error(`Unsupported step action '${step.action}'`);
  }
}

async function sampleStepProbes(page, excludeSelector) {
  return page.evaluate(async (excludeSel) => {
    const jsErrorsSnapshot = window.__BRULION_JS_ERRORS__?.snapshot?.() ?? null;
    const longTasksMs = Array.isArray(window.__BRULION_FLOW_LONG_TASKS__)
      ? window.__BRULION_FLOW_LONG_TASKS__.splice(0, window.__BRULION_FLOW_LONG_TASKS__.length)
      : [];
    const visibleText = document.body?.innerText ?? '';
    const uiChunks = [];
    if (document.body) {
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const val = node.nodeValue ?? '';
        if (!val.trim()) continue;
        const parent = node.parentElement;
        if (!parent || parent.closest(excludeSel)) continue;
        uiChunks.push(val);
      }
    }
    let health;
    try {
      const mod = await window.__BRULION_QA_COVERAGE__?.layoutProbe?.();
      health = mod?.collectLayoutHealth ? mod.collectLayoutHealth() : { probeMissing: true };
    } catch {
      health = { probeMissing: true };
    }
    return {
      jsErrorsSnapshot,
      longTasksMs,
      visibleText,
      uiCopyText: uiChunks.join('\n'),
      health,
      activeDestination: window.__BRULION_FLOW_HARNESS__?.getStateSummary?.()?.activeDestination ?? 'journal',
    };
  }, excludeSelector);
}

function mergeCoverageSnapshot(acc, snap) {
  if (!snap) return;
  for (const id of snap.destinations ?? []) acc.destinations.add(id);
  for (const id of snap.settingsSections ?? []) acc.settingsSections.add(id);
  for (const id of snap.overlays ?? []) acc.overlays.add(id);
  for (const id of snap.surfaces ?? []) acc.surfaces.add(id);
  for (const id of snap.menus ?? []) acc.menus.add(id);
  for (const profile of snap.appearances ?? []) {
    const key = [
      profile.theme,
      profile.language,
      profile.density,
      profile.borderlessSheet ? 'borderless' : 'framed',
      profile.viewport,
      profile.editorMode,
      profile.vimMode ? 'vim' : 'novim',
    ].join('|');
    acc.appearances.set(key, profile);
  }
}

async function captureCdpPng(cdp, page) {
  if (cdp) {
    try {
      const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
      return Buffer.from(data, 'base64');
    } catch {
      // Fallback to Playwright screenshot if CDP session detached during error handling.
    }
  }
  return page.screenshot({ type: 'png', animations: 'disabled' });
}

async function runWorkerPool({
  browser,
  baseUrl,
  flows,
  workers,
  isMobile,
  manifestDestinations,
  allowList,
  snapshotCache,
  waitForWasmAppBoot,
  coverageAcc,
  frameCheckpoints,
  capturedFrames,
  framesMode = 'off',
  ringSize = DEFAULT_RING_BUFFER_SIZE,
  resetBackendTimings,
  resetTotalTimings,
  stepTimings,
  failures,
}) {
  if (flows.length === 0) {
    return { passedFlows: 0, totalSteps: 0, mainFrameNavigations: 0 };
  }
  const poolSize = Math.min(workers, flows.length);
  const queue = [...flows];
  let passedFlows = 0;
  let totalSteps = 0;
  let mainFrameNavigations = 0;
  const platform = isMobile ? 'android' : 'desktop';

  const runOneWorker = async (workerId) => {
    const firstViewport = parseViewport(flows[0].viewport);
    const context = await browser.newContext({
      viewport: { width: firstViewport.width, height: firstViewport.height },
      hasTouch: isMobile,
      isMobile,
      locale: 'pl-PL',
      colorScheme: 'dark',
    });

    const page = await context.newPage();
    let cdp = null;
    try {
      cdp = await context.newCDPSession(page);
    } catch {
      cdp = null;
    }
    const pageErrors = [];
    const consoleErrors = [];
    let workerNavs = 0;

    page.on('framenavigated', (frame) => {
      if (frame === page.mainFrame()) workerNavs += 1;
    });
    page.on('pageerror', (err) => pageErrors.push(err?.stack || String(err)));
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });

    try {
      await page.goto(`${baseUrl}/?flowHarness=1`, { waitUntil: 'domcontentloaded' });
      await waitForWasmAppBoot(page);
      // Install on the top-level frame only: context.addInitScript injects into every child iframe,
      // causing Chromium to log a console.error when ComponentGallery mounts EmbedFrame with sandbox="".
      await page.evaluate(() => {
        window.__BRULION_FLOW_LONG_TASKS__ = [];
        if (typeof PerformanceObserver === 'function') {
          try {
            const obs = new PerformanceObserver((list) => {
              for (const entry of list.getEntries()) {
                window.__BRULION_FLOW_LONG_TASKS__.push(entry.duration);
              }
            });
            obs.observe({ type: 'longtask', buffered: false });
          } catch {
            // Engine without longtask observer support: empty list reported honestly.
          }
        }
      });
      const harnessActive = await page.evaluate(
        () => window.__BRULION_FLOW_HARNESS__?.isActive?.() === true,
      );
      if (!harnessActive) {
        throw new Error(`Worker ${workerId}: __BRULION_FLOW_HARNESS__ failed to activate`);
      }

      const tracker = createLayoutTracker({ list: allowList, platform, fullRun: false });

      while (queue.length > 0) {
        const flow = queue.shift();
        if (!flow) break;
        const vp = parseViewport(flow.viewport);
        await page.setViewportSize({ width: vp.width, height: vp.height });
        pageErrors.length = 0;
        consoleErrors.length = 0;

        const clockUtcMs = flow.clockUtcMs ?? DEFAULT_FLOW_FIXED_NOW_MS;
        const timeZone = flow.timeZone ?? 'UTC';
        const appearanceKey = JSON.stringify(flow.appearance ?? {});
        const cacheKey = `${flow.fixture}|${clockUtcMs}|${appearanceKey}`;
        let snapshotJson = snapshotCache.get(cacheKey);
        if (!snapshotJson) {
          const baseJson = buildFlowSnapshotJson(flow.fixture, { fixedNow: clockUtcMs });
          snapshotJson = applyAppearanceToSnapshotJson(baseJson, flow.appearance);
          snapshotCache.set(cacheKey, snapshotJson);
        }

        const budgets = {
          maxStepMs: flow.budgets?.maxStepMs ?? DEFAULT_MAX_STEP_MS,
          maxLongTaskMs: flow.budgets?.maxLongTaskMs ?? DEFAULT_MAX_LONG_TASK_MS,
        };
        const ring = new FrameRingBuffer(ringSize);
        const recordedKeys = new Set();

        const pushCapturedFrame = (frameEntry) => {
          if (recordedKeys.has(frameEntry.key)) return;
          recordedKeys.add(frameEntry.key);
          capturedFrames.push(frameEntry);
        };

        let flowOk = true;
        try {
          const resetRes = await page.evaluate(
            ({ json, utcMs, tz }) =>
              window.__BRULION_FLOW_HARNESS__.resetForFlow(json, {
                clockUtcMs: utcMs,
                timeZone: tz,
                suppressMotion: true,
              }),
            { json: snapshotJson, utcMs: clockUtcMs, tz: timeZone },
          );
          resetBackendTimings.push({ flowId: flow.id, durationMs: resetRes.backendResetMs });
          resetTotalTimings.push({ flowId: flow.id, durationMs: resetRes.totalResetMs });

          if (flow.acp) {
            await page.evaluate(
              (acpConfig) => window.__BRULION_FLOW_HARNESS__?.configureScriptedAcp?.(acpConfig),
              flow.acp,
            );
          }

          if (flow.appearance?.borderlessSheet === false) {
            await applyBorderlessSheetViaUi(page, isMobile, false, manifestDestinations);
          }

          await page.evaluate(() => {
            if (Array.isArray(window.__BRULION_FLOW_LONG_TASKS__)) {
              window.__BRULION_FLOW_LONG_TASKS__.length = 0;
            }
          });
          await waitForNextFrame(page);

          let activeDest = 'journal';
          for (let i = 0; i < flow.steps.length; i += 1) {
            const step = flow.steps[i];
            totalSteps += 1;
            const t0 = performance.now();
            let actionErr = null;
            let actionMeta = {};
            try {
              actionMeta = await executeStepAction(page, step, {
                isMobile,
                manifestDestinations,
                frameCheckpoints,
                flowId: flow.id,
                stepIndex: i,
              });
              if (actionMeta.destination) activeDest = actionMeta.destination;
            } catch (err) {
              actionErr = err instanceof Error ? err.message : String(err);
            }
            const stepDurationMs = performance.now() - t0;
            stepTimings.push({ flowId: flow.id, stepIndex: i, action: step.action, durationMs: stepDurationMs });

            const probe = await sampleStepProbes(page, USER_TEXT_EXCLUDE_SELECTOR);
            const surface = `destinations/${probe.activeDestination || activeDest}`;
            const gateRes = evaluateStepGates({
              step,
              surface,
              platform,
              allowList,
              tracker,
              jsErrorsSnapshot: probe.jsErrorsSnapshot,
              pageErrors,
              consoleErrors,
              health: probe.health,
              visibleText: probe.visibleText,
              uiCopyText: probe.uiCopyText,
              stepDurationMs,
              longTasksMs: probe.longTasksMs,
              budgets,
            });

            pageErrors.length = 0;
            consoleErrors.length = 0;
            await page.evaluate(() => window.__BRULION_JS_ERRORS__?.reset?.());

            const combinedViolations = actionErr ? [actionErr, ...gateRes.violations] : gateRes.violations;
            const stepFailed =
              combinedViolations.length > 0 &&
              !(step.expectError && actionErr && !gateRes.latencyViolations?.length);

            const isCheckpoint = step.action === 'captureFrame' && Boolean(actionMeta.captureLabel);
            const shouldCaptureForMode =
              framesMode === 'all' || (framesMode === 'checkpoints' && isCheckpoint);

            if (shouldCaptureForMode || stepFailed) {
              const label = isCheckpoint ? actionMeta.captureLabel : step.action;
              const target = formatStepTarget(step);
              const key = buildFrameKey({ flowId: flow.id, stepIndex: i, label });
              const pngBuffer = await captureCdpPng(cdp, page);
              const frameEntry = {
                key,
                flowId: flow.id,
                fixture: flow.fixture,
                viewport: flow.viewport,
                appearance: flow.appearance,
                stepIndex: i,
                action: step.action,
                target,
                label,
                overlay: formatFrameOverlayLabel({
                  flowId: flow.id,
                  fixture: flow.fixture,
                  stepIndex: i,
                  action: step.action,
                  target,
                }),
                durationMs: stepDurationMs,
                failed: stepFailed,
                violations: stepFailed ? combinedViolations : [],
                trigger: stepFailed ? 'failure' : isCheckpoint ? 'checkpoint' : 'step',
                pngBuffer,
              };
              if (framesMode === 'all' || isCheckpoint) {
                ring.push(frameEntry);
              }
              if (shouldCaptureForMode) {
                pushCapturedFrame(frameEntry);
              }
              if (stepFailed) {
                for (const buffered of ring.flush()) {
                  pushCapturedFrame({
                    ...buffered,
                    trigger: buffered.key === key ? 'failure' : 'ring-buffer',
                  });
                }
                pushCapturedFrame(frameEntry);
              }
            }

            if (stepFailed) {
              flowOk = false;
              failures.push({
                flowId: flow.id,
                stepIndex: i,
                action: step.action,
                violations: combinedViolations,
              });
            }
          }

          const flowCoverage = await page.evaluate(
            () => window.__BRULION_QA_COVERAGE__?.snapshot?.() ?? null,
          );
          mergeCoverageSnapshot(coverageAcc, flowCoverage);
        } catch (err) {
          flowOk = false;
          try {
            const key = buildFrameKey({ flowId: flow.id, stepIndex: 0, label: 'reset-failure' });
            const pngBuffer = await captureCdpPng(cdp, page);
            capturedFrames.push({
              key,
              flowId: flow.id,
              fixture: flow.fixture,
              viewport: flow.viewport,
              appearance: flow.appearance,
              stepIndex: 0,
              action: 'resetForFlow',
              target: flow.fixture,
              label: 'reset-failure',
              overlay: formatFrameOverlayLabel({
                flowId: flow.id,
                fixture: flow.fixture,
                stepIndex: 0,
                action: 'resetForFlow',
                target: flow.fixture,
              }),
              durationMs: 0,
              failed: true,
              violations: [err instanceof Error ? err.message : String(err)],
              trigger: 'failure',
              pngBuffer,
            });
          } catch {
            // Best-effort failure screenshot.
          }
          failures.push({
            flowId: flow.id,
            stepIndex: null,
            action: 'resetForFlow',
            violations: [err instanceof Error ? err.message : String(err)],
          });
        }

        if (flowOk) passedFlows += 1;
      }
    } finally {
      mainFrameNavigations += workerNavs;
      await context.close();
    }
  };

  await Promise.all(Array.from({ length: poolSize }, (_, idx) => runOneWorker(idx)));
  return { passedFlows, totalSteps, mainFrameNavigations };
}

/**
 * Executes declarative `flow-spec.v1` specs against a built `brulion-wasm` static site using
 * parallel warm Chromium tabs and returns the structured JSON report.
 */
export async function runFlowSuite({
  distDir,
  flowsDir,
  flowFilter = null,
  reportDir = null,
  workers: cliWorkers = undefined,
  strictCoverage = false,
  framesMode: rawFramesMode = 'off',
  ringSize = DEFAULT_RING_BUFFER_SIZE,
  visualDiff = false,
  baselineDir = null,
  tolerance = 0,
  env = process.env,
} = {}) {
  const effectiveFramesMode =
    visualDiff && parseFramesMode(rawFramesMode) === 'off'
      ? 'checkpoints'
      : parseFramesMode(rawFramesMode);

  const manifest = await loadSurfaceManifest();
  const allowList = await loadLayoutAllowList();
  const manifestDestinations = new Map(manifest.destinations.map((d) => [d.id, d]));

  const validationOpts = {
    validDestinations: new Set(manifest.destinations.map((d) => d.id)),
    validSettingsSections: new Set(manifest.settingsSections.map((s) => s.id)),
    validFixtures: new Set(FLOW_FIXTURE_IDS),
    validDomains: new Set(VALID_FLOW_DOMAINS),
  };

  let flows = loadAndValidateFlowSpecs(flowsDir, validationOpts);
  if (flowFilter) {
    flows = flows.filter((f) => f.id === flowFilter || f.id.includes(flowFilter));
    if (flows.length === 0) {
      throw new Error(`No flow matched filter '${flowFilter}' in ${flowsDir}`);
    }
  }

  const workers = resolveFlowRunnerWorkers(env, cliWorkers);
  const { chromium } = await import('@playwright/test');
  const { startWasmSiteServer, waitForWasmAppBoot, siteDir: defaultSiteDir } = await import(
    './wasm-app-helpers.mjs'
  );

  const server = await startWasmSiteServer(distDir || defaultSiteDir);
  const browser = await chromium.launch({ headless: true });

  const desktopFlows = flows.filter((f) => !parseViewport(f.viewport).isMobile);
  const mobileFlows = flows.filter((f) => parseViewport(f.viewport).isMobile);
  const snapshotCache = new Map();
  const coverageAcc = {
    destinations: new Set(),
    settingsSections: new Set(),
    overlays: new Set(),
    surfaces: new Set(),
    menus: new Set(),
    appearances: new Map(),
  };
  const frameCheckpoints = [];
  const capturedFrames = [];
  const resetBackendTimings = [];
  const resetTotalTimings = [];
  const stepTimings = [];
  const failures = [];

  let passedFlows = 0;
  let totalSteps = 0;
  let mainFrameNavigations = 0;

  try {
    const desktopRes = await runWorkerPool({
      browser,
      baseUrl: server.baseUrl,
      flows: desktopFlows,
      workers,
      isMobile: false,
      manifestDestinations,
      allowList,
      snapshotCache,
      waitForWasmAppBoot,
      coverageAcc,
      frameCheckpoints,
      capturedFrames,
      framesMode: effectiveFramesMode,
      ringSize,
      resetBackendTimings,
      resetTotalTimings,
      stepTimings,
      failures,
    });
    const mobileRes = await runWorkerPool({
      browser,
      baseUrl: server.baseUrl,
      flows: mobileFlows,
      workers,
      isMobile: true,
      manifestDestinations,
      allowList,
      snapshotCache,
      waitForWasmAppBoot,
      coverageAcc,
      frameCheckpoints,
      capturedFrames,
      framesMode: effectiveFramesMode,
      ringSize,
      resetBackendTimings,
      resetTotalTimings,
      stepTimings,
      failures,
    });

    passedFlows = desktopRes.passedFlows + mobileRes.passedFlows;
    totalSteps = desktopRes.totalSteps + mobileRes.totalSteps;
    mainFrameNavigations = desktopRes.mainFrameNavigations + mobileRes.mainFrameNavigations;
  } finally {
    await browser.close();
    await server.close();
  }

  let visualDiffSummary = null;
  let frameMetadata = [];
  if (reportDir && capturedFrames.length > 0) {
    mkdirSync(reportDir, { recursive: true });
    const framesDir = path.join(reportDir, 'frames');
    frameMetadata = capturedFrames.map((frame) => {
      const written = writeLabeledFrame({
        framesDir,
        frame,
        lang: frame.appearance?.language ?? 'pl',
        theme: frame.appearance?.theme ?? 'dark',
      });
      return {
        key: written.key,
        flowId: frame.flowId,
        fixture: frame.fixture,
        viewport: frame.viewport,
        stepIndex: frame.stepIndex,
        action: frame.action,
        target: frame.target,
        label: frame.label,
        overlay: frame.overlay,
        durationMs: frame.durationMs,
        failed: frame.failed,
        violations: frame.violations,
        trigger: frame.trigger,
        width: written.width,
        height: written.height,
        relPath: `frames/${written.fileName}`,
      };
    });

    if (visualDiff) {
      visualDiffSummary = compareCapturedFrames({
        frames: capturedFrames,
        baselineDir,
        outDir: reportDir,
        tolerance,
      });
      if (!visualDiffSummary.ok) {
        for (const entry of visualDiffSummary.entries) {
          if (entry.status === 'changed' || entry.status === 'size-changed' || entry.status === 'removed') {
            failures.push({
              flowId: entry.key,
              stepIndex: null,
              action: 'visualDiff',
              violations: [
                entry.status === 'changed'
                  ? `visual diff changed ${entry.changedPixels} px (${((entry.ratio ?? 0) * 100).toFixed(2)}%) bbox=${JSON.stringify(entry.bbox)}`
                  : `visual diff status: ${entry.status}`,
              ],
            });
          }
        }
      }
    }
  } else if (reportDir && visualDiff) {
    visualDiffSummary = compareCapturedFrames({
      frames: [],
      baselineDir,
      outDir: reportDir,
      tolerance,
    });
  }

  const coverageSnapshot = {
    destinations: [...coverageAcc.destinations].sort(),
    settingsSections: [...coverageAcc.settingsSections].sort(),
    overlays: [...coverageAcc.overlays].sort(),
    surfaces: [...coverageAcc.surfaces].sort(),
    menus: [...coverageAcc.menus].sort(),
    appearances: [...coverageAcc.appearances.values()],
  };
  const coverage = summarizeBrowserCoverage({ coverageSnapshot, manifest });

  const coverageOk =
    !strictCoverage ||
    (coverage.destinations.missing.length === 0 &&
      coverage.settingsSections.missing.length === 0 &&
      coverage.pairwise.ok);

  const report = {
    schema: 1,
    ok: failures.length === 0 && coverageOk,
    workers,
    framesMode: effectiveFramesMode,
    totalFlows: flows.length,
    passedFlows,
    failedFlows: flows.length - passedFlows,
    totalSteps,
    mainFrameNavigations,
    resetBackendTimings: summarizeTimings(resetBackendTimings),
    resetTotalTimings: summarizeTimings(resetTotalTimings),
    stepTimings: summarizeTimings(stepTimings),
    frameCheckpoints,
    capturedFrames: frameMetadata,
    visualDiff: visualDiffSummary,
    coverage,
    failures,
  };

  if (reportDir) {
    mkdirSync(reportDir, { recursive: true });
    writeFileSync(path.join(reportDir, 'flow-report.json'), `${JSON.stringify(report, null, 2)}\n`, 'utf8');
    writeFileSync(path.join(reportDir, 'flow-report.md'), formatFlowReportMarkdown(report), 'utf8');
    if (frameMetadata.length > 0 || visualDiffSummary) {
      writeFilmstripReport({
        reportDir,
        report,
        frames: frameMetadata,
        visualDiff: visualDiffSummary,
        baselineDir,
      });
    }
  }

  return report;
}
