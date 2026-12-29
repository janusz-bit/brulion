// SPDX-License-Identifier: MIT
//
// Strict, zero-dependency validator and loader for declarative `flow-spec.v1` JSON UI flow specs
// (`docs/UI-FLOW-SPEC.md` §4.3).
//
// - Pure Node 22 stdlib (no JSON-schema npm dependencies, no extra scripting languages).
// - Fail-closed: rejects malformed objects, unknown actions, missing or unexpected properties,
//   invalid viewports/themes/languages/densities/editor modes, unknown fixtures/domains/destinations,
//   unsafe vault paths, and invalid latency budgets with explicit path-aware error messages.

import fs from 'node:fs';
import path from 'node:path';

export const FLOW_SPEC_SCHEMA_VERSION = 1;

export const VALID_FLOW_DOMAINS = Object.freeze([
  'editor',
  'planning',
  'knowledge',
  'settings',
  'ai-extensions',
  'android-native',
  'desktop-native',
  'menus',
]);

export const VALID_THEMES = Object.freeze(['dark', 'light']);
export const VALID_LANGUAGES = Object.freeze(['pl', 'en', 'de']);
export const VALID_DENSITIES = Object.freeze(['comfortable', 'compact', 'spacious']);
export const VALID_EDITOR_MODES = Object.freeze(['outliner', 'source']);
export const VALID_VIEWPORTS = Object.freeze([
  '1280x800',
  '412x915',
  '390x844',
  '360x800',
  '844x390',
]);
export const VALID_SCROLL_DIRECTIONS = Object.freeze(['up', 'down', 'left', 'right']);

export const DEFAULT_MAX_STEP_MS = 2_000;
export const DEFAULT_MAX_LONG_TASK_MS = 500;

const SAFE_ID_RE = /^[a-z0-9][a-z0-9._-]{0,95}$/i;
const SAFE_FRAME_LABEL_RE = /^[a-z0-9][a-z0-9._-]{0,79}$/i;
const MAX_ZONE_NAME_LEN = 64;

const ALLOWED_TOP_LEVEL_KEYS = new Set([
  'schema',
  'id',
  'description',
  'domain',
  'fixture',
  'clockUtcMs',
  'timeZone',
  'viewport',
  'appearance',
  'budgets',
  'acp',
  'steps',
]);

export const VALID_ACP_SCENARIOS = Object.freeze([
  'idle',
  'coding',
  'approval',
  'diff',
  'question',
  'error',
  'cancel',
]);

const ALLOWED_ACP_KEYS = new Set([
  'scenario',
  'threadId',
  'sessionId',
  'agentId',
  'agentName',
  'workingDir',
  'model',
  'delayMs',
  'streamingText',
  'streamingThoughts',
  'errorMessage',
]);

const ALLOWED_APPEARANCE_KEYS = new Set([
  'theme',
  'language',
  'density',
  'borderlessSheet',
  'editorMode',
  'vimMode',
]);

const ALLOWED_BUDGET_KEYS = new Set(['maxStepMs', 'maxLongTaskMs']);

const SELECTOR_KEYS = ['objectName', 'type', 'label', 'selector'];

const ALLOWED_STEP_KEYS_BY_ACTION = Object.freeze({
  navigate: new Set(['action', 'to', 'section', 'expectError']),
  openSettingsSection: new Set(['action', 'section', 'expectError']),
  click: new Set(['action', ...SELECTOR_KEYS, 'index', 'expectError']),
  doubleClick: new Set(['action', ...SELECTOR_KEYS, 'index', 'expectError']),
  type: new Set(['action', ...SELECTOR_KEYS, 'text', 'clear', 'expectError']),
  paste: new Set(['action', ...SELECTOR_KEYS, 'text', 'expectError']),
  key: new Set(['action', 'sequence', 'expectError']),
  scroll: new Set(['action', ...SELECTOR_KEYS, 'direction', 'amount', 'expectError']),
  waitFor: new Set(['action', ...SELECTOR_KEYS, 'hidden', 'route', 'timeoutMs', 'expectError']),
  assertVisible: new Set(['action', ...SELECTOR_KEYS, 'expectError']),
  assertHidden: new Set(['action', ...SELECTOR_KEYS, 'expectError']),
  assertText: new Set(['action', ...SELECTOR_KEYS, 'contains', 'equals', 'notContains', 'expectError']),
  assertAttribute: new Set(['action', ...SELECTOR_KEYS, 'name', 'value', 'expectError']),
  assertVaultFile: new Set(['action', 'path', 'exists', 'contains', 'notContains', 'equals', 'expectError']),
  assertState: new Set([
    'action',
    'language',
    'theme',
    'density',
    'borderlessSheet',
    'editorMode',
    'vimMode',
    'destination',
    'hasOverlay',
    'expectError',
  ]),
  setAppearance: new Set(['action', ...ALLOWED_APPEARANCE_KEYS, 'expectError']),
  captureFrame: new Set(['action', 'label', 'expectError']),
});

export const FLOW_ACTIONS = Object.freeze(Object.keys(ALLOWED_STEP_KEYS_BY_ACTION));

export class FlowSpecValidationError extends Error {
  /** @param {string} source @param {string[]} errors */
  constructor(source, errors) {
    super(`Invalid flow spec '${source}':\n  - ${errors.join('\n  - ')}`);
    this.name = 'FlowSpecValidationError';
    this.source = source;
    this.errors = errors;
  }
}

function isPlainObject(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function rejectUnknownKeys(obj, allowed, prefix, errors) {
  for (const key of Object.keys(obj)) {
    if (!allowed.has(key)) {
      const label = prefix ? `${prefix}.${key}` : key;
      errors.push(`${label}: unexpected property`);
    }
  }
}

function hasAnySelector(step) {
  return SELECTOR_KEYS.some((k) => typeof step[k] === 'string' && step[k].length > 0);
}

function validateSelectorFields(step, prefix, errors, { required }) {
  for (const key of SELECTOR_KEYS) {
    if (step[key] !== undefined && (typeof step[key] !== 'string' || step[key].trim().length === 0)) {
      errors.push(`${prefix}.${key}: must be a non-empty string`);
    }
  }
  if (required && !hasAnySelector(step)) {
    errors.push(`${prefix}: requires at least one selector (${SELECTOR_KEYS.join(', ')})`);
  }
}

function isSafeRelativeVaultPath(relPath) {
  if (typeof relPath !== 'string' || relPath.length === 0) return false;
  if (relPath.startsWith('/') || relPath.endsWith('/')) return false;
  if (relPath.includes('\\') || relPath.includes('\0')) return false;
  const segments = relPath.split('/');
  return segments.every((seg) => seg.length > 0 && seg !== '.' && seg !== '..');
}

function validateAppearanceObject(appearance, prefix, errors, { requireNonEmpty = false } = {}) {
  if (!isPlainObject(appearance)) {
    errors.push(`${prefix}: expected a JSON object`);
    return;
  }
  rejectUnknownKeys(appearance, ALLOWED_APPEARANCE_KEYS, prefix, errors);

  const keys = Object.keys(appearance).filter((k) => k !== 'action' && k !== 'expectError');
  if (requireNonEmpty && keys.length === 0) {
    errors.push(`${prefix}: must specify at least one appearance property`);
  }

  if (appearance.theme !== undefined && !VALID_THEMES.includes(appearance.theme)) {
    errors.push(`${prefix}.theme: invalid value '${String(appearance.theme)}' (expected ${VALID_THEMES.join(', ')})`);
  }
  if (appearance.language !== undefined && !VALID_LANGUAGES.includes(appearance.language)) {
    errors.push(
      `${prefix}.language: invalid value '${String(appearance.language)}' (expected ${VALID_LANGUAGES.join(', ')})`,
    );
  }
  if (appearance.density !== undefined && !VALID_DENSITIES.includes(appearance.density)) {
    errors.push(
      `${prefix}.density: invalid value '${String(appearance.density)}' (expected ${VALID_DENSITIES.join(', ')})`,
    );
  }
  if (appearance.editorMode !== undefined && !VALID_EDITOR_MODES.includes(appearance.editorMode)) {
    errors.push(
      `${prefix}.editorMode: invalid value '${String(appearance.editorMode)}' (expected ${VALID_EDITOR_MODES.join(', ')})`,
    );
  }
  if (appearance.borderlessSheet !== undefined && typeof appearance.borderlessSheet !== 'boolean') {
    errors.push(`${prefix}.borderlessSheet: must be a boolean`);
  }
  if (appearance.vimMode !== undefined && typeof appearance.vimMode !== 'boolean') {
    errors.push(`${prefix}.vimMode: must be a boolean`);
  }
}

function validateStep(step, index, opts, errors) {
  const prefix = `steps[${index}]`;
  if (!isPlainObject(step)) {
    errors.push(`${prefix}: expected a JSON object`);
    return;
  }
  const { action } = step;
  if (typeof action !== 'string' || !(action in ALLOWED_STEP_KEYS_BY_ACTION)) {
    errors.push(
      `${prefix}.action: unknown action '${String(action)}' (expected one of: ${FLOW_ACTIONS.join(', ')})`,
    );
    return;
  }
  rejectUnknownKeys(step, ALLOWED_STEP_KEYS_BY_ACTION[action], prefix, errors);

  if (step.expectError !== undefined && typeof step.expectError !== 'boolean') {
    errors.push(`${prefix}.expectError: must be a boolean`);
  }

  switch (action) {
    case 'navigate': {
      if (typeof step.to !== 'string' || step.to.length === 0) {
        errors.push(`${prefix}.to: must be a non-empty destination id`);
      } else if (opts.validDestinations && !opts.validDestinations.has(step.to)) {
        errors.push(`${prefix}.to: unknown destination '${step.to}'`);
      }
      if (step.section !== undefined) {
        if (typeof step.section !== 'string' || step.section.length === 0) {
          errors.push(`${prefix}.section: must be a non-empty settings section id`);
        } else if (opts.validSettingsSections && !opts.validSettingsSections.has(step.section)) {
          errors.push(`${prefix}.section: unknown settings section '${step.section}'`);
        }
      }
      break;
    }
    case 'openSettingsSection': {
      if (typeof step.section !== 'string' || step.section.length === 0) {
        errors.push(`${prefix}.section: must be a non-empty settings section id`);
      } else if (opts.validSettingsSections && !opts.validSettingsSections.has(step.section)) {
        errors.push(`${prefix}.section: unknown settings section '${step.section}'`);
      }
      break;
    }
    case 'click':
    case 'doubleClick': {
      validateSelectorFields(step, prefix, errors, { required: true });
      if (step.index !== undefined && (!Number.isInteger(step.index) || step.index < 0)) {
        errors.push(`${prefix}.index: must be a non-negative integer`);
      }
      break;
    }
    case 'type':
    case 'paste': {
      validateSelectorFields(step, prefix, errors, { required: false });
      if (typeof step.text !== 'string') {
        errors.push(`${prefix}.text: must be a string`);
      }
      if (action === 'type' && step.clear !== undefined && typeof step.clear !== 'boolean') {
        errors.push(`${prefix}.clear: must be a boolean`);
      }
      break;
    }
    case 'key': {
      if (typeof step.sequence !== 'string' || step.sequence.trim().length === 0) {
        errors.push(`${prefix}.sequence: must be a non-empty key sequence`);
      }
      break;
    }
    case 'scroll': {
      validateSelectorFields(step, prefix, errors, { required: false });
      if (!VALID_SCROLL_DIRECTIONS.includes(step.direction)) {
        errors.push(
          `${prefix}.direction: must be one of ${VALID_SCROLL_DIRECTIONS.join(', ')}`,
        );
      }
      if (
        step.amount !== undefined &&
        (!Number.isInteger(step.amount) || step.amount <= 0)
      ) {
        errors.push(`${prefix}.amount: must be a positive integer`);
      }
      break;
    }
    case 'waitFor': {
      validateSelectorFields(step, prefix, errors, { required: false });
      const hasRoute = typeof step.route === 'string' && step.route.length > 0;
      if (!hasAnySelector(step) && !hasRoute) {
        errors.push(`${prefix}: requires a selector or non-empty 'route'`);
      }
      if (step.hidden !== undefined && typeof step.hidden !== 'boolean') {
        errors.push(`${prefix}.hidden: must be a boolean`);
      }
      if (step.timeoutMs !== undefined && (!Number.isInteger(step.timeoutMs) || step.timeoutMs <= 0)) {
        errors.push(`${prefix}.timeoutMs: must be a positive integer`);
      }
      break;
    }
    case 'assertVisible':
    case 'assertHidden': {
      validateSelectorFields(step, prefix, errors, { required: true });
      break;
    }
    case 'assertText': {
      validateSelectorFields(step, prefix, errors, { required: true });
      const hasAssertion =
        typeof step.contains === 'string' ||
        typeof step.equals === 'string' ||
        typeof step.notContains === 'string';
      if (!hasAssertion) {
        errors.push(`${prefix}: requires at least one of contains, equals, notContains`);
      }
      for (const k of ['contains', 'equals', 'notContains']) {
        if (step[k] !== undefined && typeof step[k] !== 'string') {
          errors.push(`${prefix}.${k}: must be a string`);
        }
      }
      break;
    }
    case 'assertAttribute': {
      validateSelectorFields(step, prefix, errors, { required: true });
      if (typeof step.name !== 'string' || step.name.trim().length === 0) {
        errors.push(`${prefix}.name: must be a non-empty attribute name`);
      }
      if (typeof step.value !== 'string') {
        errors.push(`${prefix}.value: must be a string`);
      }
      break;
    }
    case 'assertVaultFile': {
      if (!isSafeRelativeVaultPath(step.path)) {
        errors.push(`${prefix}.path: unsafe or invalid relative vault path '${String(step.path)}'`);
      }
      const hasAssertion =
        typeof step.exists === 'boolean' ||
        typeof step.contains === 'string' ||
        typeof step.notContains === 'string' ||
        typeof step.equals === 'string';
      if (!hasAssertion) {
        errors.push(`${prefix}: requires at least one of exists, contains, notContains, equals`);
      }
      if (step.exists !== undefined && typeof step.exists !== 'boolean') {
        errors.push(`${prefix}.exists: must be a boolean`);
      }
      for (const k of ['contains', 'notContains', 'equals']) {
        if (step[k] !== undefined && typeof step[k] !== 'string') {
          errors.push(`${prefix}.${k}: must be a string`);
        }
      }
      break;
    }
    case 'assertState': {
      const stateKeys = Object.keys(step).filter((k) => k !== 'action' && k !== 'expectError');
      if (stateKeys.length === 0) {
        errors.push(`${prefix}: must assert at least one state field`);
      }
      if (step.theme !== undefined && !VALID_THEMES.includes(step.theme)) {
        errors.push(`${prefix}.theme: invalid value '${String(step.theme)}'`);
      }
      if (step.language !== undefined && !VALID_LANGUAGES.includes(step.language)) {
        errors.push(`${prefix}.language: invalid value '${String(step.language)}'`);
      }
      if (step.density !== undefined && !VALID_DENSITIES.includes(step.density)) {
        errors.push(`${prefix}.density: invalid value '${String(step.density)}'`);
      }
      if (step.editorMode !== undefined && !VALID_EDITOR_MODES.includes(step.editorMode)) {
        errors.push(`${prefix}.editorMode: invalid value '${String(step.editorMode)}'`);
      }
      for (const boolKey of ['borderlessSheet', 'vimMode', 'hasOverlay']) {
        if (step[boolKey] !== undefined && typeof step[boolKey] !== 'boolean') {
          errors.push(`${prefix}.${boolKey}: must be a boolean`);
        }
      }
      if (step.destination !== undefined) {
        if (typeof step.destination !== 'string' || !step.destination) {
          errors.push(`${prefix}.destination: must be a non-empty destination id`);
        } else if (opts.validDestinations && !opts.validDestinations.has(step.destination)) {
          errors.push(`${prefix}.destination: unknown destination '${step.destination}'`);
        }
      }
      break;
    }
    case 'setAppearance': {
      const allowedWithoutMeta = new Set(ALLOWED_APPEARANCE_KEYS);
      const copy = {};
      for (const key of allowedWithoutMeta) {
        if (step[key] !== undefined) copy[key] = step[key];
      }
      validateAppearanceObject(copy, `${prefix} (setAppearance)`, errors, { requireNonEmpty: true });
      break;
    }
    case 'captureFrame': {
      if (typeof step.label !== 'string' || !SAFE_FRAME_LABEL_RE.test(step.label)) {
        errors.push(`${prefix}.label: must match ${SAFE_FRAME_LABEL_RE}`);
      }
      break;
    }
    default:
      errors.push(`${prefix}.action: unsupported action '${action}'`);
  }
}

/**
 * Validates a parsed `flow-spec.v1` object and returns a list of actionable error strings.
 * Returns `[]` when valid.
 */
export function collectFlowSpecErrors(spec, opts = {}) {
  const errors = [];
  if (!isPlainObject(spec)) {
    return ['root: expected a JSON object'];
  }
  rejectUnknownKeys(spec, ALLOWED_TOP_LEVEL_KEYS, '', errors);

  if (spec.schema !== FLOW_SPEC_SCHEMA_VERSION) {
    errors.push(`schema: got ${String(spec.schema)} (expected ${FLOW_SPEC_SCHEMA_VERSION})`);
  }
  if (typeof spec.id !== 'string' || !SAFE_ID_RE.test(spec.id)) {
    errors.push(`id: must be a safe non-empty identifier matching ${SAFE_ID_RE}`);
  }
  if (spec.description !== undefined && typeof spec.description !== 'string') {
    errors.push('description: must be a string');
  }

  const domainSet = opts.validDomains ?? new Set(VALID_FLOW_DOMAINS);
  if (typeof spec.domain !== 'string' || !domainSet.has(spec.domain)) {
    errors.push(
      `domain: invalid domain '${String(spec.domain)}' (expected one of: ${[...domainSet].join(', ')})`,
    );
  }

  if (typeof spec.fixture !== 'string' || spec.fixture.length === 0) {
    errors.push('fixture: must be a non-empty fixture id');
  } else if (opts.validFixtures && !opts.validFixtures.has(spec.fixture)) {
    errors.push(
      `fixture: unknown fixture '${spec.fixture}' (expected one of: ${[...opts.validFixtures].join(', ')})`,
    );
  }

  if (spec.clockUtcMs !== undefined) {
    if (
      typeof spec.clockUtcMs !== 'number' ||
      !Number.isFinite(spec.clockUtcMs) ||
      !Number.isSafeInteger(spec.clockUtcMs)
    ) {
      errors.push(`clockUtcMs: must be a finite safe integer UTC epoch ms (got ${String(spec.clockUtcMs)})`);
    }
  }

  if (spec.timeZone !== undefined && spec.timeZone !== null) {
    if (
      typeof spec.timeZone !== 'string' ||
      spec.timeZone.length === 0 ||
      spec.timeZone.trim() !== spec.timeZone ||
      spec.timeZone.length > MAX_ZONE_NAME_LEN ||
      !/^[\x20-\x7e]+$/.test(spec.timeZone)
    ) {
      errors.push(`timeZone: invalid time zone '${String(spec.timeZone)}'`);
    }
  }

  if (typeof spec.viewport !== 'string' || !VALID_VIEWPORTS.includes(spec.viewport)) {
    errors.push(
      `viewport: invalid viewport '${String(spec.viewport)}' (expected one of: ${VALID_VIEWPORTS.join(', ')})`,
    );
  }

  if (spec.appearance !== undefined) {
    validateAppearanceObject(spec.appearance, 'appearance', errors);
  }

  if (spec.budgets !== undefined) {
    if (!isPlainObject(spec.budgets)) {
      errors.push('budgets: expected a JSON object');
    } else {
      rejectUnknownKeys(spec.budgets, ALLOWED_BUDGET_KEYS, 'budgets', errors);
      if (
        spec.budgets.maxStepMs !== undefined &&
        (typeof spec.budgets.maxStepMs !== 'number' ||
          !Number.isFinite(spec.budgets.maxStepMs) ||
          spec.budgets.maxStepMs <= 0)
      ) {
        errors.push(`budgets.maxStepMs: must be a positive finite number (got ${String(spec.budgets.maxStepMs)})`);
      }
      if (
        spec.budgets.maxLongTaskMs !== undefined &&
        (typeof spec.budgets.maxLongTaskMs !== 'number' ||
          !Number.isFinite(spec.budgets.maxLongTaskMs) ||
          spec.budgets.maxLongTaskMs <= 0)
      ) {
        errors.push(
          `budgets.maxLongTaskMs: must be a positive finite number (got ${String(spec.budgets.maxLongTaskMs)})`,
        );
      }
    }
  }

  if (spec.acp !== undefined) {
    if (!isPlainObject(spec.acp)) {
      errors.push('acp: expected a JSON object');
    } else {
      rejectUnknownKeys(spec.acp, ALLOWED_ACP_KEYS, 'acp', errors);
      if (spec.acp.scenario !== undefined && !VALID_ACP_SCENARIOS.includes(spec.acp.scenario)) {
        errors.push(
          `acp.scenario: invalid value '${String(spec.acp.scenario)}' (expected ${VALID_ACP_SCENARIOS.join(', ')})`,
        );
      }
      for (const strKey of [
        'threadId',
        'sessionId',
        'agentId',
        'agentName',
        'workingDir',
        'model',
        'streamingText',
        'streamingThoughts',
        'errorMessage',
      ]) {
        if (spec.acp[strKey] !== undefined && typeof spec.acp[strKey] !== 'string') {
          errors.push(`acp.${strKey}: must be a string`);
        }
      }
      if (
        spec.acp.delayMs !== undefined &&
        (typeof spec.acp.delayMs !== 'number' || !Number.isFinite(spec.acp.delayMs) || spec.acp.delayMs < 0)
      ) {
        errors.push(`acp.delayMs: must be a non-negative finite number (got ${String(spec.acp.delayMs)})`);
      }
    }
  }

  if (!Array.isArray(spec.steps) || spec.steps.length === 0) {
    errors.push('steps: must be a non-empty array');
  } else {
    spec.steps.forEach((step, idx) => validateStep(step, idx, opts, errors));
  }

  return errors;
}

/** Validates a `flow-spec.v1` object and throws `FlowSpecValidationError` on any violation. */
export function validateFlowSpec(spec, opts = {}) {
  const source = opts.source ?? spec?.id ?? '<inline>';
  const errors = collectFlowSpecErrors(spec, opts);
  if (errors.length > 0) {
    throw new FlowSpecValidationError(source, errors);
  }
  return spec;
}

/** Parses a canonical viewport string into Playwright dimensions & QA viewport classification. */
export function parseViewport(viewportStr) {
  if (typeof viewportStr !== 'string' || !VALID_VIEWPORTS.includes(viewportStr)) {
    throw new RangeError(
      `Invalid viewport '${String(viewportStr)}' (expected one of: ${VALID_VIEWPORTS.join(', ')})`,
    );
  }
  const [wRaw, hRaw] = viewportStr.split('x');
  const width = Number.parseInt(wRaw, 10);
  const height = Number.parseInt(hRaw, 10);
  const isLandscapePhone = width > height && height <= 500;
  const isMobile = isLandscapePhone || width < 600;
  let qaViewport = 'desktop';
  if (isLandscapePhone) {
    qaViewport = 'landscape';
  } else if (isMobile) {
    qaViewport = width <= 375 ? 'narrow' : 'portrait';
  }
  return {
    width,
    height,
    isMobile,
    hasTouch: isMobile,
    qaViewport,
  };
}

/**
 * Overlays `flow-spec.v1` appearance settings onto a `VaultSnapshot` v1 JSON payload using the
 * exact `camelCase` field names of `brulion-app-shell::protocol::AppSettingsSnapshot`.
 * Does not mutate `files`.
 */
export function applyAppearanceToSnapshotJson(snapshotJson, appearance) {
  if (!appearance || Object.keys(appearance).length === 0) {
    return snapshotJson;
  }
  const snapshot = JSON.parse(snapshotJson);
  const settings = {
    language: 'pl',
    dark: true,
    newLook: true,
    accent: 'coral',
    outlineStyle: 'dots',
    reduceMotion: false,
    defaultNoteMode: 'outline',
    ...(snapshot.settings && typeof snapshot.settings === 'object' ? snapshot.settings : {}),
  };

  if (appearance.theme === 'dark' || appearance.theme === 'light') {
    settings.dark = appearance.theme === 'dark';
    settings.themeMode = appearance.theme;
  }
  if (appearance.language !== undefined) {
    settings.language = appearance.language;
  }
  if (appearance.density !== undefined) {
    settings.density = appearance.density;
  }
  if (appearance.editorMode !== undefined) {
    settings.editorSourceMode = appearance.editorMode === 'source';
  }
  if (appearance.vimMode !== undefined) {
    settings.vimMode = Boolean(appearance.vimMode);
  }

  return JSON.stringify({ ...snapshot, settings });
}

/** Loads, parses, validates, and deduplicates all `*.flow.json` files in `flowsDir` (sorted). */
export function loadAndValidateFlowSpecs(flowsDir, opts = {}) {
  const entries = fs
    .readdirSync(flowsDir, { withFileTypes: true })
    .filter((e) => e.isFile() && e.name.endsWith('.flow.json'))
    .map((e) => e.name)
    .sort((a, b) => a.localeCompare(b));

  const seenIds = new Map();
  const specs = [];

  for (const name of entries) {
    const filePath = path.join(flowsDir, name);
    let parsed;
    try {
      parsed = JSON.parse(fs.readFileSync(filePath, 'utf8'));
    } catch (err) {
      throw new FlowSpecValidationError(filePath, [
        `invalid JSON: ${err instanceof Error ? err.message : String(err)}`,
      ]);
    }
    const validated = validateFlowSpec(parsed, { ...opts, source: filePath });
    if (seenIds.has(validated.id)) {
      throw new FlowSpecValidationError(filePath, [
        `duplicate flow id '${validated.id}' (already defined in ${seenIds.get(validated.id)})`,
      ]);
    }
    seenIds.set(validated.id, filePath);
    specs.push(validated);
  }

  return specs;
}
