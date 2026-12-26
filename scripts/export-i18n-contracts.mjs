#!/usr/bin/env node
// SPDX-License-Identifier: MIT
/**
 * Exports Brulion's trilingual web UI catalogs (`web/src/i18n/{en,pl,de}.ts`) into
 * platform-neutral JSON files under `contracts/i18n/{en,pl,de}.json` so native platform UIs
 * (SwiftUI, Jetpack Compose, GTK4, WinUI 3, or Blood) can consume the exact same 6,200+ strings
 * without importing TypeScript.
 *
 * Usage:
 *   node scripts/export-i18n-contracts.mjs [--check] [--root <repo-root>]
 */

import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const SCHEMA_VERSION = 1;
const LOCALES = ['en', 'pl', 'de'];

function parseArgs(argv) {
  let check = false;
  let root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--check') {
      check = true;
    } else if (arg === '--root') {
      const next = argv[i + 1];
      if (!next) {
        throw new Error('--root requires a directory path');
      }
      root = path.resolve(next);
      i += 1;
    } else if (arg === '-h' || arg === '--help') {
      console.log('usage: node scripts/export-i18n-contracts.mjs [--check] [--root <dir>]');
      process.exit(0);
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }
  return { check, root };
}

function sortedEntries(dict) {
  const keys = Object.keys(dict).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const out = {};
  for (const key of keys) {
    const value = dict[key];
    if (typeof value !== 'string') {
      throw new Error(`translation key "${key}" is not a string (got ${typeof value})`);
    }
    out[key] = value;
  }
  return { keys, messages: out };
}

async function loadLocale(root, locale) {
  const sourcePath = path.join(root, 'web', 'src', 'i18n', `${locale}.ts`);
  const mod = await import(`${pathToFileURL(sourcePath).href}?t=${Date.now()}`);
  const dict = mod[locale];
  if (!dict || typeof dict !== 'object') {
    throw new Error(`${sourcePath}: missing named export "${locale}"`);
  }
  return sortedEntries(dict);
}

function renderCatalogJson(locale, keys, messages) {
  const doc = {
    schemaVersion: SCHEMA_VERSION,
    locale,
    keyCount: keys.length,
    messages,
  };
  return `${JSON.stringify(doc, null, 2)}\n`;
}

async function main() {
  const { check, root } = parseArgs(process.argv.slice(2));
  const loaded = new Map();
  for (const locale of LOCALES) {
    loaded.set(locale, await loadLocale(root, locale));
  }

  const enKeys = loaded.get('en').keys;
  for (const locale of LOCALES) {
    const localeKeys = loaded.get(locale).keys;
    if (localeKeys.length !== enKeys.length) {
      throw new Error(
        `locale key count mismatch: en=${enKeys.length}, ${locale}=${localeKeys.length}`,
      );
    }
    for (let i = 0; i < enKeys.length; i += 1) {
      if (localeKeys[i] !== enKeys[i]) {
        throw new Error(`locale key mismatch at index ${i}: en=${enKeys[i]}, ${locale}=${localeKeys[i]}`);
      }
    }
  }

  const outDir = path.join(root, 'contracts', 'i18n');
  let stale = false;
  for (const locale of LOCALES) {
    const { keys, messages } = loaded.get(locale);
    const rendered = renderCatalogJson(locale, keys, messages);
    const targetPath = path.join(outDir, `${locale}.json`);
    if (check) {
      const existing = fs.existsSync(targetPath) ? fs.readFileSync(targetPath, 'utf8') : null;
      if (existing !== rendered) {
        console.error(
          `contracts/i18n/${locale}.json differs from web/src/i18n/${locale}.ts; regenerate with: node scripts/export-i18n-contracts.mjs`,
        );
        stale = true;
      }
    } else {
      fs.mkdirSync(outDir, { recursive: true });
      fs.writeFileSync(targetPath, rendered, 'utf8');
    }
  }

  if (stale) {
    process.exit(1);
  }
}

main().catch((err) => {
  console.error(`export-i18n-contracts: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
