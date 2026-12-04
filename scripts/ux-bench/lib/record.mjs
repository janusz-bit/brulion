// record.mjs — what a scenario run did, for the UX benchmark (docs/UX-BENCHMARK.md): its steps (a
// user's actions: clicks or taps, keys or chords, typed strings), its screenshots and its timings,
// written as <out>/<app>/<variant>/<scenario>/result.json beside the screenshots.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export class Recorder {
  constructor({ out, app, variant, scenario, title }) {
    this.dir = join(out, app, variant, scenario);
    rmSync(this.dir, { recursive: true, force: true }); // a run replaces the scenario's last one
    mkdirSync(this.dir, { recursive: true });
    this.data = {
      app, variant, scenario, title, started: new Date().toISOString(), status: 'running',
      steps: [], shots: [], timings: {}, notes: [], counts: { clicks: 0, keys: 0, typed: 0, chars: 0, actions: 0 },
    };
    this.t0 = Date.now();
  }

  // One user action. kind: click | tap | key | type | scroll | drag. `what` says what was aimed at
  // ("the Projects folder", "Ctrl+O"), `chars` the length of a typed text.
  step(kind, what, extra = {}) {
    const c = this.data.counts;
    if (kind === 'click' || kind === 'tap' || kind === 'drag') c.clicks += 1;
    else if (kind === 'key') c.keys += 1;
    else if (kind === 'type') { c.typed += 1; c.chars += extra.chars ?? 0; }
    if (kind !== 'scroll') c.actions += 1;
    this.data.steps.push({ n: this.data.steps.length + 1, kind, what, at: Date.now() - this.t0, ...extra });
  }

  // A screenshot after the steps so far; `file` is relative to the scenario's folder.
  shotFile(name) {
    const n = String(this.data.shots.length + 1).padStart(2, '0');
    const file = `${n}-${name}.png`;
    this.data.shots.push({ file, name, afterStep: this.data.steps.length, at: Date.now() - this.t0 });
    return join(this.dir, file);
  }

  timing(name, ms) {
    this.data.timings[name] = Math.round(ms);
  }

  note(text) {
    this.data.notes.push(text);
  }

  finish(status = 'ok', error = null) {
    this.data.status = status;
    if (error) this.data.error = String(error?.stack ?? error).slice(0, 4000);
    this.data.durationMs = Date.now() - this.t0;
    writeFileSync(join(this.dir, 'result.json'), JSON.stringify(this.data, null, 2) + '\n');
    return this.data;
  }
}
