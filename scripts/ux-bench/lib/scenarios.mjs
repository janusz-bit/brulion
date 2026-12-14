// scenarios.mjs — the UX benchmark's scenarios (docs/UX-BENCHMARK.md "Scenarios"): the same task in
// every app where it applies. Each driver (brulion.mjs, obsidian.mjs, t3code.mjs) implements the
// ids it can; the others are "n/a" for that app (an app without the feature scores what it offers,
// never a free win: see the rubric).
export const SCENARIOS = [
  { id: 'first-run', group: 'notes', title: 'First run: from the first launch to typing the first note (or the first agent thread)',
    apps: ['brulion', 'obsidian', 't3code'] },
  { id: 'open-edit', group: 'notes', title: 'Open the note "Home renovation" (folder Projects) from the sidebar and add a sentence to its first item',
    apps: ['brulion', 'obsidian'] },
  { id: 'outline', group: 'notes', title: 'Outline: in today\'s journal add a sub-item under "Dinner idea", move it above its sibling, then collapse "Dinner idea"',
    apps: ['brulion', 'obsidian'] },
  { id: 'link-backlinks', group: 'notes', title: 'Link and backlinks: link "Recipes" from today\'s journal through the link suggestions, follow the link, see the backlinks',
    apps: ['brulion', 'obsidian'] },
  { id: 'daily', group: 'notes', title: 'Daily note: from another note, open today\'s journal and write "Call the plumber at 5 pm"',
    apps: ['brulion', 'obsidian'] },
  { id: 'switcher', group: 'notes', title: 'Quick switcher: open the note "Spanish" by typing part of its name',
    apps: ['brulion', 'obsidian'] },
  { id: 'search', group: 'notes', title: 'Full-text search: find every note mentioning "paint" and open one result',
    apps: ['brulion', 'obsidian'] },
  { id: 'palette', group: 'notes', title: 'Command palette: open it and create a new note (thread in T3 Code) through it',
    apps: ['brulion', 'obsidian', 't3code'] },
  { id: 'tasks', group: 'notes', title: 'Tasks and calendar: see the open tasks with their dates, then this month\'s calendar',
    apps: ['brulion', 'obsidian'] },
  { id: 'settings', group: 'all', title: 'Settings: open the settings and make the text larger',
    apps: ['brulion', 'obsidian', 't3code'] },
  { id: 'theme', group: 'all', title: 'Theme: switch the app from dark to light (the main screen in both)',
    apps: ['brulion', 'obsidian', 't3code'] },
  { id: 'keyboard', group: 'all', title: 'Keyboard only: create a note "Groceries" with two items, link it from today\'s journal and follow the link; the focus ring on Tab',
    apps: ['brulion', 'obsidian'] },
  { id: 'agent-start', group: 'agents', title: 'Agent thread: in project "pantry" start a new thread and send "Add tablespoons to the unit converter and run the tests"',
    apps: ['brulion', 't3code'] },
  { id: 'agent-stream', group: 'agents', title: 'Agent thread: read the answer while it streams, the plan and the tool calls',
    apps: ['brulion', 't3code'] },
  { id: 'agent-approve', group: 'agents', title: 'Agent thread: the agent asks to run a command; approve it once',
    apps: ['brulion', 't3code'] },
  { id: 'agent-diff', group: 'agents', title: 'Agent thread: review the diff the turn made',
    apps: ['brulion', 't3code'] },
  { id: 'agent-terminal', group: 'agents', title: 'Agent thread: open the project\'s terminal and run "git status"',
    apps: ['brulion', 't3code'] },
  { id: 'agent-switch', group: 'agents', title: 'Agent thread: switch to the other thread ("Explain the converter") and back',
    apps: ['brulion', 't3code'] },
  { id: 'phone', group: 'all', title: 'Phone (412×915, touch): the home screen, navigation to a note, editing it, and search',
    apps: ['brulion', 'obsidian', 't3code'] },
];

export const PROMPT = 'Add tablespoons to the unit converter and run the tests';
export const PROMPT2 = 'Explain the converter';
// The round's clock: the notes' "today" (lib/sample-notebook.mjs) and Obsidian's shifted clock.
// Brulion (Tauri) runs on the real clock, so the default is today at 10:00; run-round.sh sets
// UXB_NOW once for the whole round.
const pad = (n) => String(n).padStart(2, '0');
const d = new Date();
export const NOW = process.env.UXB_NOW ?? `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} 10:00`;
