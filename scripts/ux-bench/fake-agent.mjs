#!/usr/bin/env node
// fake-agent.mjs — the UX benchmark's coding agent (docs/UX-BENCHMARK.md): speaks the Agent Client
// Protocol on stdin/stdout and plays the same scripted turns for Brulion's Code mode and for T3 Code,
// so both apps show the same thread. No model, no network: everything it says is written below.
//
// What it answers depends on the user's newest message:
//   "… tablespoon …"  the full coding turn: a thought, a plan of three steps, a read of
//                     pantry/units.py, an edit of it (the file really changes; the tool call carries
//                     the diff), a shell command `python3 -m unittest -q` that first asks for
//                     permission (session/request_permission: allow once / always / reject), runs in
//                     the session's folder and shows its output, then a Markdown answer streamed in
//                     chunks (a heading, a list, a table, a code block)
//   "… explain …"     a short streamed explanation with a code span and a list, no tools
//   anything else     "I can add a unit (try “add tablespoons”) or explain the converter."
// A rejected permission skips the command and says so; session/cancel ends the turn ("cancelled").
//
// Environment: UXB_AGENT_DELAY_MS (default 220) — the pause between streamed chunks, so a screenshot
// can catch an answer being written; UXB_AGENT_LOG — a file every received line is appended to.
import { appendFileSync, readFileSync, writeFileSync, existsSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join, isAbsolute, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

export const FAKE_AGENT_INFO = Object.freeze({
  id: 'bench',
  name: 'Bench Agent',
  version: '1.0.0',
});

export const FAKE_AGENT_MODEL_OPTIONS = Object.freeze([
  { value: 'bench-large', name: 'Bench Large', description: 'The scripted benchmark model' },
  { value: 'bench-small', name: 'Bench Small', description: 'The same script, smaller name' },
]);

export const FAKE_AGENT_PLAN_STEPS = Object.freeze([
  'Read the unit converter',
  'Add tablespoons to the units',
  'Run the tests',
]);

export const FAKE_AGENT_UNITS_PATH = 'pantry/units.py';

export const FAKE_AGENT_UNITS_OLD = `    "ml": 1.0,
    "l": 1000.0,
    "tsp": 4.93,
    "cup": 240.0,
}`;

export const FAKE_AGENT_UNITS_NEW = `    "ml": 1.0,
    "l": 1000.0,
    "tsp": 4.93,
    "tbsp": 14.79,
    "cup": 240.0,
}`;

export const FAKE_AGENT_CODING_THOUGHT =
  'The converter keeps its units in one table; tablespoons are missing, so I will add them and run the tests.';

export const FAKE_AGENT_PERMISSION_COMMAND = 'python3 -m unittest -q';

export const FAKE_AGENT_PERMISSION_OPTIONS = Object.freeze([
  { optionId: 'allow-once', name: 'Allow once', kind: 'allow_once' },
  { optionId: 'allow-always', name: 'Always allow', kind: 'allow_always' },
  { optionId: 'reject', name: 'Reject', kind: 'reject_once' },
]);

export const FAKE_AGENT_EXPLAIN_TEXT = `The converter (\`pantry/units.py\`) keeps every unit as its size in millilitres:

1. \`convert(amount, from_unit, to_unit)\` turns the amount into millilitres with the first unit,
2. then divides by the second unit's size,
3. and rounds to two decimals.

An unknown unit raises \`ValueError\` with the units it knows, so a typo in a recipe is caught at once.`;

export const FAKE_AGENT_DEFAULT_TEXT =
  'I can add a unit (try “add tablespoons”) or explain the converter.';

export const FAKE_AGENT_ERROR_MESSAGE = 'Scripted agent fault: upstream tool process exited with code 1.';

export const FAKE_AGENT_QUESTION_CARD = Object.freeze({
  id: 'uxb-q-1',
  prompt: 'Which rounding precision should convert() use for tablespoons?',
  allowCustom: true,
  options: Object.freeze([
    { id: '2dp', label: 'Two decimal places', description: 'Matches tsp and cup output' },
    { id: '3dp', label: 'Three decimal places', description: 'Preserves finer lab measurements' },
  ]),
});

export function buildFakeAgentCodingSummary(allowed, ranCode = 0) {
  const result = !allowed ? 'I did not run the tests, since running commands was refused.'
    : ranCode === 0 ? 'All tests pass.' : `The tests failed (exit code ${ranCode}).`;
  return `## Tablespoons added

I added **tablespoons** to \`pantry/units.py\`, so recipes can now be scaled from \`tbsp\` as well:

- \`tbsp\` converts at **14.79 ml**, between \`tsp\` and \`cup\`
- \`convert(2, "tbsp", "ml")\` now gives \`29.58\`
- nothing else changed: the other units and their tests stay as they were

| Unit | Millilitres |
|------|------------:|
| tsp  | 4.93 |
| tbsp | 14.79 |
| cup  | 240.00 |

\`\`\`python
>>> convert(2, "tbsp", "ml")
29.58
\`\`\`

${result}`;
}

export function classifyFakeAgentPrompt(text) {
  const lower = String(text ?? '').toLowerCase();
  if (/tablespoon|tbsp/.test(lower)) return 'coding';
  if (/explain/.test(lower)) return 'explain';
  if (/\berror\b|\bfault\b|\bfail\b/.test(lower)) return 'error';
  if (/\bquestion\b|\bask\b/.test(lower)) return 'question';
  return 'default';
}

const DELAY = Number(process.env.UXB_AGENT_DELAY_MS ?? 220);
const LOG = process.env.UXB_AGENT_LOG ?? '';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
const reply = (id, result) => send({ id, result });
const fail = (id, code, message) => send({ id, error: { code, message } });
const update = (sessionId, u) => send({ method: 'session/update', params: { sessionId, update: u } });

let nextRequest = 1;
const waiting = new Map(); // our request id → resolve
function ask(method, params) {
  const id = `uxb-${nextRequest++}`;
  send({ id, method, params });
  return new Promise((resolveFn) => waiting.set(id, resolveFn));
}

const sessions = new Map(); // id → {cwd, model, cancelled, running}
let sessionCount = 0;
let model = 'bench-large';

function configOptions() {
  return [{
    id: 'model', name: 'Model', category: 'model', type: 'select', currentValue: model,
    options: FAKE_AGENT_MODEL_OPTIONS.map((o) => ({ ...o })),
  }];
}

async function stream(session, s, text, kind = 'agent_message_chunk') {
  // Words in small groups, as a model's tokens arrive.
  const parts = text.match(/\S+\s*|\s+/g) ?? [text];
  for (let i = 0; i < parts.length; i += 4) {
    if (s.cancelled) return false;
    update(session, { sessionUpdate: kind, content: { type: 'text', text: parts.slice(i, i + 4).join('') } });
    await sleep(DELAY);
  }
  return !s.cancelled;
}

function plan(session, statuses) {
  update(session, {
    sessionUpdate: 'plan',
    entries: FAKE_AGENT_PLAN_STEPS.map((content, i) => ({ content, priority: 'medium', status: statuses[i] })),
  });
}

function runTests(cwd) {
  return new Promise((resolveFn) => {
    const child = spawn('python3', ['-m', 'unittest', '-q'], { cwd, env: process.env });
    let out = '';
    child.stdout.on('data', (b) => { out += b; });
    child.stderr.on('data', (b) => { out += b; });
    child.on('error', (e) => resolveFn({ code: 127, out: String(e.message) }));
    child.on('close', (code) => resolveFn({ code: code ?? 1, out }));
  });
}

async function codingTurn(session, s) {
  const cwd = s.cwd;
  const file = join(cwd, 'pantry', 'units.py');
  if (!(await stream(session, s, FAKE_AGENT_CODING_THOUGHT, 'agent_thought_chunk'))) return 'cancelled';
  plan(session, ['in_progress', 'pending', 'pending']);
  await sleep(DELAY);

  update(session, { sessionUpdate: 'tool_call', toolCallId: 'read-1', title: 'Read pantry/units.py', kind: 'read',
    status: 'in_progress', locations: [{ path: file, line: 1 }], rawInput: { path: file } });
  await sleep(DELAY * 2);
  const before = existsSync(file) ? readFileSync(file, 'utf8') : '';
  update(session, { sessionUpdate: 'tool_call_update', toolCallId: 'read-1', status: 'completed',
    content: [{ type: 'content', content: { type: 'text', text: '```python\n' + before.split('\n').slice(0, 12).join('\n') + '\n```' } }] });
  plan(session, ['completed', 'in_progress', 'pending']);
  await sleep(DELAY);

  const after = before.includes('"tbsp"') ? before : before.replace(FAKE_AGENT_UNITS_OLD, FAKE_AGENT_UNITS_NEW);
  update(session, { sessionUpdate: 'tool_call', toolCallId: 'edit-1', title: 'Edit pantry/units.py', kind: 'edit',
    status: 'in_progress', locations: [{ path: file, line: 8 }],
    rawInput: { file_path: file, old_string: '    "tsp": 4.93,\n', new_string: '    "tsp": 4.93,\n    "tbsp": 14.79,\n' } });
  await sleep(DELAY * 2);
  if (s.cancelled) return 'cancelled';
  writeFileSync(file, after);
  update(session, { sessionUpdate: 'tool_call_update', toolCallId: 'edit-1', status: 'completed',
    content: [{ type: 'diff', path: file, oldText: before, newText: after }] });
  plan(session, ['completed', 'completed', 'in_progress']);
  await sleep(DELAY);

  const command = FAKE_AGENT_PERMISSION_COMMAND;
  const toolCall = { toolCallId: 'run-1', title: command, kind: 'execute', status: 'pending',
    rawInput: { command, description: 'Run the unit tests' } };
  update(session, { sessionUpdate: 'tool_call', ...toolCall });
  const answer = await ask('session/request_permission', {
    sessionId: session, toolCall,
    options: FAKE_AGENT_PERMISSION_OPTIONS.map((o) => ({ ...o })),
  });
  if (s.cancelled) return 'cancelled';
  const outcome = answer?.result?.outcome;
  const allowed = outcome?.outcome === 'selected' && String(outcome.optionId ?? '').startsWith('allow');
  let ran = null;
  if (allowed) {
    update(session, { sessionUpdate: 'tool_call_update', toolCallId: 'run-1', status: 'in_progress' });
    ran = await runTests(cwd);
    update(session, { sessionUpdate: 'tool_call_update', toolCallId: 'run-1', status: ran.code === 0 ? 'completed' : 'failed',
      content: [{ type: 'content', content: { type: 'text', text: '```\n$ ' + command + '\n' + ran.out.trim() + '\n```' } }],
      rawOutput: { exitCode: ran.code, output: ran.out } });
    plan(session, ['completed', 'completed', ran.code === 0 ? 'completed' : 'failed']);
  } else {
    update(session, { sessionUpdate: 'tool_call_update', toolCallId: 'run-1', status: 'failed',
      content: [{ type: 'content', content: { type: 'text', text: 'Not run: the permission was refused.' } }] });
  }
  await sleep(DELAY);

  const text = buildFakeAgentCodingSummary(allowed, ran?.code ?? 0);
  if (!(await stream(session, s, text))) return 'cancelled';
  return 'end_turn';
}

async function explainTurn(session, s) {
  return (await stream(session, s, FAKE_AGENT_EXPLAIN_TEXT)) ? 'end_turn' : 'cancelled';
}

async function prompt(id, params) {
  const session = params.sessionId;
  const s = sessions.get(session);
  if (!s) return fail(id, -32602, 'unknown session');
  s.cancelled = false;
  s.running = true;
  const text = (params.prompt ?? []).filter((b) => b.type === 'text').map((b) => b.text).join('\n');
  const scenario = classifyFakeAgentPrompt(text);
  let stopReason;
  try {
    if (scenario === 'coding') stopReason = await codingTurn(session, s);
    else if (scenario === 'explain') stopReason = await explainTurn(session, s);
    else if (scenario === 'error') {
      await stream(session, s, 'Running scripted failing check before reporting an error…', 'agent_thought_chunk');
      s.running = false;
      return fail(id, -32000, FAKE_AGENT_ERROR_MESSAGE);
    } else if (scenario === 'question') {
      const choices = FAKE_AGENT_QUESTION_CARD.options.map((o) => `- ${o.label}`).join('\n');
      stopReason = (await stream(session, s, `${FAKE_AGENT_QUESTION_CARD.prompt}\n\n${choices}`)) ? 'end_turn' : 'cancelled';
    } else stopReason = (await stream(session, s, FAKE_AGENT_DEFAULT_TEXT)) ? 'end_turn' : 'cancelled';
  } catch (e) {
    update(session, { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: `\n\n(fake agent error: ${e.message})` } });
    stopReason = 'end_turn';
  }
  s.running = false;
  reply(id, { stopReason });
}

function startStdioLoop() {
  const rl = createInterface({ input: process.stdin });
  rl.on('line', (line) => {
    if (!line.trim()) return;
    if (LOG) { try { appendFileSync(LOG, line + '\n'); } catch { /* no log */ } }
    let m;
    try { m = JSON.parse(line); } catch { return; }
    const { id, method, params = {} } = m;
    if (!method) { // an answer to one of our requests
      const resolveFn = waiting.get(id);
      if (resolveFn) { waiting.delete(id); resolveFn(m); }
      return;
    }
    switch (method) {
      case 'initialize':
        return reply(id, {
          protocolVersion: 1,
          agentInfo: { name: 'bench-agent', title: 'Bench Agent', version: '1.0.0' },
          agentCapabilities: { loadSession: false, promptCapabilities: { image: false, audio: false, embeddedContext: true } },
          authMethods: [],
        });
      case 'authenticate':
        return reply(id, {});
      case 'session/new': {
        const sessionId = `uxb-session-${++sessionCount}`;
        const cwd = params.cwd && isAbsolute(params.cwd) ? params.cwd : process.cwd();
        sessions.set(sessionId, { cwd, cancelled: false, running: false });
        reply(id, { sessionId, configOptions: configOptions() });
        update(sessionId, { sessionUpdate: 'available_commands_update', availableCommands: [
          { name: 'review', description: 'Review the changes' },
        ] });
        return;
      }
      case 'session/set_config_option':
        if (params.configId === 'model' && typeof params.value === 'string') model = params.value;
        return reply(id, { configOptions: configOptions() });
      case 'session/set_model':
        if (typeof params.modelId === 'string') model = params.modelId;
        return reply(id, {});
      case 'session/set_mode':
        return reply(id, {});
      case 'session/prompt':
        prompt(id, params);
        return;
      case 'session/cancel': {
        const s = sessions.get(params.sessionId);
        if (s) s.cancelled = true;
        for (const [rid, resolveFn] of waiting) { waiting.delete(rid); resolveFn({ result: { outcome: { outcome: 'cancelled' } } }); }
        return;
      }
      default:
        if (id !== undefined) fail(id, -32601, `method not found: ${method}`);
    }
  });
  rl.on('close', () => process.exit(0));
}

const isMain = process.argv[1] && resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url));
if (isMain) {
  startStdioLoop();
}
