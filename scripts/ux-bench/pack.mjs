#!/usr/bin/env node
// pack.mjs — blind judging packets for the UX benchmark (docs/UX-BENCHMARK.md "Judging"): every
// scenario judged by `--judges` (3) different judges; each judge gets a packet of scenarios with the
// apps labelled A, B, C in an order drawn for that judge and scenario (seeded, so a round can be
// packed again identically), an overview sheet per app (its screenshots tiled with what each step
// did) and the full screenshots, the step lists with counts, the notes with the apps' names taken
// out, and the rubric. The key (label → app) is written apart from the packets.
//
//   node scripts/ux-bench/pack.mjs --runs <round>/runs --out <dir for packets> --key <key.json> \
//     --magick <bin/magick> [--font <DejaVuSans.ttf>] [--judges 3] [--per-judge 7] [--seed 1]
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { SCENARIOS } from './lib/scenarios.mjs';
import { PRIMARY_VARIANTS as PRIMARY } from './lib/primary.mjs';

const args = { judges: 3, perJudge: 7, seed: 1, prefix: 'j' };
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; ++i) {
  const k = argv[i].replace(/^--/, '').replace(/-(\w)/g, (_, c) => c.toUpperCase());
  args[k] = ['judges', 'perJudge', 'seed'].includes(k) ? Number(argv[++i]) : argv[++i];
}
for (const k of ['runs', 'out', 'key', 'magick']) if (!args[k]) throw new Error(`--${k} is required`);
// --only a,b --prefix r: judge again only these scenarios (runs made again after a fix of the
// harness), in packets rNN added to the existing key; their earlier packets' votes for them are
// marked superseded (aggregate.mjs then uses the new ones only).
const only = args.only ? String(args.only).split(',').filter(Boolean) : null;
const here = new URL('.', import.meta.url).pathname;

// A small seeded generator (mulberry32): the same seed packs the same packets.
function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6D2B79F5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const rand = rng(args.seed);
const shuffle = (xs) => { const a = [...xs]; for (let i = a.length - 1; i > 0; --i) { const j = Math.floor(rand() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; } return a; };

// Key names as one vocabulary (the drivers name keys as their remote controls do: brulion-cli's
// "Return", the browser's "ArrowLeft"), so a step's wording does not tell the apps apart.
const keyName = (s) => String(s).replace(/\bReturn\b/g, 'Enter').replace(/\bArrow(Left|Right|Up|Down)\b/g, '$1');
const scrub = (s) => keyName(s)
  .replace(/T3 Code's|Obsidian's|Brulion's/g, "the app's")
  .replace(/\bT3 Code\b|\bObsidian\b|\bBrulion\b/g, 'the app');

function result(app, scenario) {
  const variant = (scenario === 'phone' ? PRIMARY.phone : PRIMARY.desktop)[app];
  const dir = join(args.runs, app, variant, scenario);
  const f = join(dir, 'result.json');
  if (!existsSync(f)) return null;
  return { dir, variant, r: JSON.parse(readFileSync(f, 'utf8')) };
}

// The scenarios with at least two apps' runs.
const scenarios = SCENARIOS.filter((s) => !only || only.includes(s.id)).map((s) => ({ ...s, runs: Object.fromEntries(s.apps.map((a) => [a, result(a, s.id)]).filter(([, v]) => v && v.r.shots.length)) }))
  .filter((s) => Object.keys(s.runs).length >= 2);

// Coverage: `judges` rounds, each a fresh shuffle of the scenarios cut into packets of `perJudge`.
if (!only) rmSync(args.out, { recursive: true, force: true });
mkdirSync(args.out, { recursive: true });
const packets = [];
for (let c = 0; c < args.judges; ++c) {
  const order = shuffle(scenarios);
  const count = Math.ceil(order.length / args.perJudge);
  for (let p = 0; p < count; ++p) packets.push(order.filter((_, i) => i % count === p));
}

const key = only && existsSync(args.key) ? JSON.parse(readFileSync(args.key, 'utf8')) : { seed: args.seed, packets: {} };
key.superseded ??= {};
if (only) {
  for (const [packet, map] of Object.entries(key.packets))
    for (const scenario of Object.keys(map)) if (only.includes(scenario) && !packet.startsWith(args.prefix)) (key.superseded[scenario] ??= []).push(packet);
}
packets.forEach((list, n) => {
  const id = `${args.prefix}${String(n + 1).padStart(2, '0')}`;
  rmSync(join(args.out, id), { recursive: true, force: true });
  const dir = join(args.out, id);
  mkdirSync(join(dir, 'full'), { recursive: true });
  key.packets[id] = {};
  let md = `# Packet ${id}\n\nJudge the scenarios below with the rubric (rubric.md in this folder). For each scenario\n` +
    `look at every app's overview sheet (\`<scenario>-<label>.jpg\`: its screenshots in order, each\n` +
    `captioned with the step it followed); open a full-size screenshot in \`full/\` when a detail matters\n` +
    `(contrast, focus rings, small text). Steps are the user's actions in order; "chars" is the length\n` +
    `of typed text.\n\n`;
  for (const s of list) {
    const apps = shuffle(Object.keys(s.runs));
    const labels = {};
    apps.forEach((app, i) => { labels['ABC'[i]] = app; });
    key.packets[id][s.id] = labels;
    md += `## ${s.id}: ${s.title}\n\n`;
    for (const [label, app] of Object.entries(labels)) {
      const { dir: runDir, r } = s.runs[app];
      const shots = r.shots.filter((x) => x.name !== 'error');
      const tiles = [];
      for (const [i, shot] of shots.entries()) {
        const name = `${s.id}-${label}-${String(i + 1).padStart(2, '0')}.png`;
        copyFileSync(join(runDir, shot.file), join(dir, 'full', name));
        const step = shot.afterStep ? r.steps[shot.afterStep - 1] : null;
        const caption = `${label}${i + 1} · ${shot.name}` + (step ? ` — after step ${step.n} (${step.kind}: ${scrub(step.what).slice(0, 60)})` : ' — before any step');
        tiles.push(['-label', caption, join(dir, 'full', name)]);
      }
      const phone = s.id === 'phone';
      const geometry = phone ? '360x800+6+6' : '780x488+6+6';
      // (montage's settings before the pictures: they apply to the captions that follow.)
      const m = spawnSync(args.magick, ['montage', ...(args.font ? ['-font', args.font] : []), '-pointsize', '15',
        '-background', '#d8d8d8', '-fill', '#111111', '-tile', phone ? '4x' : '2x', '-geometry', geometry,
        ...tiles.flat(), join(dir, `${s.id}-${label}.jpg`)], { encoding: 'utf8' });
      if (m.status !== 0) throw new Error(`montage: ${m.stderr}`);
      const c = r.counts;
      md += `### App ${label}\n\n- Overview: \`${s.id}-${label}.jpg\`; screenshots \`full/${s.id}-${label}-NN.png\`\n` +
        `- Steps: ${c.actions} (${c.clicks} clicks or taps, ${c.keys} keys, ${c.typed} typed texts of ${c.chars} characters)` +
        `${r.status !== 'ok' ? ` — the run did not finish: ${scrub(String(r.error ?? '').split('\n')[0]).slice(0, 160)}` : ''}\n`;
      for (const st of r.steps) md += `  ${st.n}. ${st.kind}: ${scrub(st.what)}${st.chars ? ` (${st.chars} chars)` : ''}${st.estimated ? ' — estimated, not driven' : ''}\n`;
      if (r.notes.length) md += `- Notes: ${r.notes.map(scrub).join('; ')}\n`;
      md += '\n';
    }
  }
  copyFileSync(join(here, 'rubric.md'), join(dir, 'rubric.md'));
  writeFileSync(join(dir, 'packet.md'), md);
});
writeFileSync(args.key, JSON.stringify(key, null, 2) + '\n');
console.log(`${packets.length} packets (${scenarios.length} scenarios × ${args.judges} judges) in ${args.out}`);
