#!/usr/bin/env node
// sample-notebook.mjs — Brulion's English sample notebook for the UX benchmark (docs/UX-BENCHMARK.md
// "Content"), written as plain files. The desktop app has no start option that seeds it, so
// the files come from the checked-in English sample texts in `sample-notebook-en.json` and the
// paths and dates mirrored here from the retired `demo_vault_files()`.
//
//   node scripts/ux-bench/lib/sample-notebook.mjs <folder> "YYYY-MM-DD HH:mm"
//
// Writes the 15 files and `.brulion/config.json` (new pages in the journal's mode, as
// `demo_vault_config()`) into <folder>, which must not exist yet or be empty.
import { mkdirSync, readdirSync, readFileSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';

const here = new URL('.', import.meta.url).pathname;
const SOURCE = join(here, 'sample-notebook-en.json');

// The English sample notebook texts keyed by entry name.
export function sampleTexts(source = readFileSync(SOURCE, 'utf8')) {
  return JSON.parse(source);
}

const pad = (n) => String(n).padStart(2, '0');
const iso = (d) => `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
const addDays = (d, n) => new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() + n));
// 1 = Monday … 7 = Sunday, as brulion-dates' day_of_week (ISO).
const dow = (d) => ((d.getUTCDay() + 6) % 7) + 1;
// The next given weekday after `from` (a week on when it is that day already).
const nextWeekday = (from, target) => {
  const delta = (target - dow(from) + 7) % 7;
  return addDays(from, delta === 0 ? 7 : delta);
};
// The 10th of this month while it is not past, else of the next one.
const nextTenth = (from) => from.getUTCDate() <= 10
  ? new Date(Date.UTC(from.getUTCFullYear(), from.getUTCMonth(), 10))
  : new Date(Date.UTC(from.getUTCFullYear(), from.getUTCMonth() + 1, 10));

// The files of `demo_vault_files(now, "en")`.
export function sampleFiles(now, texts) {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(now);
  if (!m) throw new Error(`the clock is "YYYY-MM-DD HH:mm", not ${JSON.stringify(now)}`);
  const today = new Date(Date.UTC(+m[1], +m[2] - 1, +m[3]));
  const shift = (n) => addDays(today, n);
  const vars = {
    today: iso(today), yesterday: iso(shift(-1)), weekAgo: iso(shift(-7)), tomorrow: iso(shift(1)),
    in2: iso(shift(2)), in3: iso(shift(3)), in5: iso(shift(5)), nextMonday: iso(nextWeekday(today, 1)),
    nextSaturday: iso(nextWeekday(today, 6)), next10th: iso(nextTenth(today)), docs: texts.DOCS_NOTEBOOK,
  };
  const t = (name) => {
    if (texts[name] === undefined) throw new Error(`sample-notebook-en.json has no ${name}`);
    return texts[name];
  };
  const fill = (name) => {
    let out = t(name);
    for (const [k, v] of Object.entries(vars)) out = out.split(`{${k}}`).join(v);
    return out;
  };
  const journal = (d) => `journals/${iso(d)}.md`;
  return [
    ['Welcome to Brulion.md', fill('WELCOME')],
    [journal(today), fill('TODAY')],
    [journal(shift(-1)), fill('YESTERDAY')],
    [journal(shift(-7)), fill('WEEK_AGO')],
    ['Projects/Home renovation.md', fill('RENOVATION')],
    ['Books 2026.md', fill('BOOKS')],
    ['Recipes.md', fill('RECIPES')],
    ['templates/journal.md', t('JOURNAL_TEMPLATE')],
    ['templates/Meeting.md', t('MEETING_TEMPLATE')],
    ['assets/floor-plan.svg', t('PLAN_SVG')],
    ['Learning/Spanish.md', fill('DECK')],
    ['Projects/Home renovation plan.canvas', t('CANVAS')],
    [journal(shift(-3)), t('THREE_DAYS_AGO')],
    [journal(shift(-14)), t('TWO_WEEKS_AGO')],
    ['Workout plan A.md', t('GYM_PLAN')],
  ];
}

export function writeSampleNotebook(folder, now) {
  if (existsSync(folder) && readdirSync(folder).length) throw new Error(`${folder} is not empty`);
  const files = sampleFiles(now, sampleTexts());
  files.push(['.brulion/config.json', JSON.stringify({ pageMode: 'outline' }, null, 4) + '\n']);
  for (const [path, content] of files) {
    mkdirSync(dirname(join(folder, path)), { recursive: true });
    writeFileSync(join(folder, path), content);
  }
  return files.length;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [folder, now] = process.argv.slice(2);
  if (!folder || !now) {
    console.error('usage: sample-notebook.mjs <folder> "YYYY-MM-DD HH:mm"');
    process.exit(2);
  }
  console.log(`sample-notebook: ${writeSampleNotebook(folder, now)} files in ${folder}`);
}
