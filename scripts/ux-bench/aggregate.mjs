#!/usr/bin/env node
// aggregate.mjs — the UX benchmark's scores (docs/UX-BENCHMARK.md "Aggregation"): the judges' votes
// (<votes>/jNN.json, labels A/B/C) mapped back to the apps through the key, the median of the judges
// per scenario, app and category, then the mean over scenarios per app and category (and per group:
// notes scenarios — Brulion against Obsidian —, agent scenarios — Brulion against T3 Code), every
// judge's reasons and problems kept; the steps and timings of each run beside them.
//
//   node scripts/ux-bench/aggregate.mjs --runs <round>/runs --key <key.json> --votes <dir> \
//     --out <round>/results  (writes results.json and results.md)
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { SCENARIOS } from './lib/scenarios.mjs';
import { PRIMARY_VARIANTS } from './lib/primary.mjs';

const args = {};
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; ++i) args[argv[i].replace(/^--/, '')] = argv[++i];
for (const k of ['runs', 'key', 'votes', 'out']) if (!args[k]) throw new Error(`--${k} is required`);

export const CATEGORIES = ['hierarchy', 'consistency', 'clarity', 'navigation', 'efficiency', 'feedback',
  'accessibility', 'aesthetics', 'onboarding', 'mobile'];
const APPS = ['brulion', 'obsidian', 't3code'];
const NAMES = { brulion: 'Brulion', obsidian: 'Obsidian', t3code: 'T3 Code' };

const key = JSON.parse(readFileSync(args.key, 'utf8'));
const median = (xs) => { const s = [...xs].sort((a, b) => a - b); const n = s.length; return n ? (n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2) : null; };
const mean = (xs) => xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null;
const r2 = (x) => x == null ? null : Math.round(x * 100) / 100;

// votes[scenario][app] = [{judge, scores, reason}], problems[] with the app named.
const votes = {};
const problems = [];
const judges = [];
for (const f of existsSync(args.votes) ? readdirSync(args.votes).filter((n) => /^[a-z]\d+\.json$/.test(n)).sort() : []) {
  const judge = f.replace('.json', '');
  const labels = key.packets[judge];
  if (!labels) continue;
  let list;
  try { list = JSON.parse(readFileSync(join(args.votes, f), 'utf8')); } catch (e) { console.error(`${f}: ${e.message}`); continue; }
  judges.push(judge);
  for (const v of list) {
    const map = labels[v.scenario];
    if (!map) continue;
    if ((key.superseded?.[v.scenario] ?? []).includes(judge)) continue; // judged again after a harness fix
    for (const [label, scores] of Object.entries(v.scores ?? {})) {
      const app = map[label];
      if (!app) continue;
      ((votes[v.scenario] ??= {})[app] ??= []).push({ judge, scores, reason: v.reasons?.[label] ?? '', best: map[v.best] === app });
    }
    for (const p of v.worst_problems ?? []) problems.push({ judge, scenario: v.scenario, app: map[p.app] ?? p.app, screen: p.screen, problem: p.problem, fix: p.fix });
  }
}

// Per scenario: the judges' median per app and category; the scenario's mean over categories.
const perScenario = {};
for (const s of SCENARIOS) {
  const byApp = votes[s.id];
  if (!byApp) continue;
  perScenario[s.id] = {};
  for (const [app, vs] of Object.entries(byApp)) {
    const cats = {};
    for (const c of CATEGORIES) {
      const xs = vs.map((v) => v.scores?.[c]).filter((x) => typeof x === 'number');
      cats[c] = xs.length ? median(xs) : null;
    }
    const vals = Object.values(cats).filter((x) => x != null);
    perScenario[s.id][app] = { categories: cats, overall: r2(mean(vals)), judges: vs.length, best: vs.filter((v) => v.best).length,
      reasons: vs.map((v) => ({ judge: v.judge, reason: v.reason })) };
  }
}

// Per app and category: the mean of the scenario medians (overall, and per group).
function table(filter) {
  const out = {};
  for (const app of APPS) {
    const cats = {};
    for (const c of CATEGORIES) {
      const xs = Object.entries(perScenario).filter(([id]) => filter(id)).map(([, a]) => a[app]?.categories[c]).filter((x) => x != null);
      cats[c] = r2(mean(xs));
    }
    const vals = Object.values(cats).filter((x) => x != null);
    out[app] = { categories: cats, overall: r2(mean(vals)), scenarios: Object.entries(perScenario).filter(([id, a]) => filter(id) && a[app]).length };
  }
  return out;
}
const group = (id) => SCENARIOS.find((s) => s.id === id)?.group;
// all: every scenario; notes: the ones of Brulion and Obsidian alone (the notes head-to-head);
// agents: the agent threads (the head-to-head with T3 Code); shared: the ones all three apps did.
const SHARED = ['first-run', 'palette', 'settings', 'theme', 'phone'];
const tables = {
  all: table(() => true),
  notes: table((id) => !SHARED.includes(id) && group(id) !== 'agents'),
  agents: table((id) => group(id) === 'agents'),
  shared: table((id) => SHARED.includes(id)),
};
const TITLES = { all: 'all scenarios (each app over the scenarios it did)', notes: 'notes head-to-head (the 8 scenarios only Brulion and Obsidian did)',
  agents: 'agent threads head-to-head (the 6 scenarios only Brulion and T3 Code did)', shared: 'shared (first run, palette, settings, theme, phone: all three)' };

// The runs' steps and timings (the judged variants).
const steps = {};
for (const s of SCENARIOS) {
  for (const app of s.apps) {
    const variant = (s.id === 'phone' ? PRIMARY_VARIANTS.phone : PRIMARY_VARIANTS.desktop)[app];
    const f = join(args.runs, app, variant, s.id, 'result.json');
    if (!existsSync(f)) continue;
    const r = JSON.parse(readFileSync(f, 'utf8'));
    (steps[s.id] ??= {})[app] = { status: r.status, counts: r.counts, timings: r.timings, notes: r.notes };
  }
}

mkdirSync(args.out, { recursive: true });
writeFileSync(join(args.out, 'results.json'), JSON.stringify({ judges, perScenario, tables, steps, problems }, null, 2) + '\n');

// Markdown.
const fmt = (x) => x == null ? '–' : x.toFixed(2).replace(/\.?0+$/, (m) => m.startsWith('.') ? '' : m);
let md = `# UX benchmark results\n\nJudges: ${judges.length} (${judges.join(', ')}). Scores 0–10: per scenario the judges' median, then the mean over scenarios.\n\n`;
for (const [name, t] of Object.entries(tables)) {
  md += `## Scores — ${TITLES[name]}\n\n`;
  md += `| Category | ${APPS.map((a) => NAMES[a]).join(' | ')} |\n|---|${APPS.map(() => '---:').join('|')}|\n`;
  for (const c of CATEGORIES) md += `| ${c} | ${APPS.map((a) => fmt(t[a].categories[c])).join(' | ')} |\n`;
  md += `| **overall** | ${APPS.map((a) => `**${fmt(t[a].overall)}**`).join(' | ')} |\n| scenarios | ${APPS.map((a) => t[a].scenarios).join(' | ')} |\n\n`;
}
md += `## Per scenario (overall, judges' median per category, mean over categories)\n\n| Scenario | ${APPS.map((a) => NAMES[a]).join(' | ')} | Steps (${APPS.map((a) => NAMES[a]).join(' / ')}) |\n|---|${APPS.map(() => '---:').join('|')}|---|\n`;
for (const s of SCENARIOS) {
  const a = perScenario[s.id] ?? {};
  const st = steps[s.id] ?? {};
  md += `| ${s.id} | ${APPS.map((x) => fmt(a[x]?.overall)).join(' | ')} | ${APPS.map((x) => st[x] ? `${st[x].counts.actions}${st[x].status === 'ok' ? '' : '!'}` : '–').join(' / ')} |\n`;
}
md += `\n## Judges' reasons\n\n`;
for (const s of SCENARIOS) {
  const a = perScenario[s.id];
  if (!a) continue;
  md += `### ${s.id}\n\n`;
  for (const [app, v] of Object.entries(a)) for (const r of v.reasons) md += `- **${NAMES[app]}** (${r.judge}): ${r.reason}\n`;
  md += '\n';
}
md += `## Problems the judges named\n\n`;
for (const p of problems) md += `- ${p.scenario} · **${NAMES[p.app] ?? p.app}** · ${p.screen ?? ''} (${p.judge}): ${p.problem} — fix: ${p.fix}\n`;
writeFileSync(join(args.out, 'results.md'), md);
console.log(md.split('\n## Per scenario')[0]);
