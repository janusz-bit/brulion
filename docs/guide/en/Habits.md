---
tags: [documentation]
brulion: document
---
# Habits

A habit is an item you want to check off regularly: meditation, running, reading. Brulion counts your streak of days without a break, shows how often you succeed and draws a month calendar. Everything stays in ordinary notes: a habit is a list item with a property, and every check-off is a task in that day's journal — so it syncs like any note and is readable in Obsidian and Logseq.

Habits are a compiled WebAssembly [[Extensions|extension]] (`nawyki`) built into Brulion and on from the start. **Settings → Extensions → Habits** switches them off (the sidebar's Habits and the palette's command go with them, your notes stay as they are) and on again; you can override them with a custom WASM plugin note in `Plugins/` declaring `overrides: nawyki` ([[Extensions#Built-in plugins: Gym, Habits, Flashcards and Assistant]]).

## The Habits view
Open **Habits** from the sidebar (below Tasks) or from the command palette (Ctrl+K, “Habits”). At the top it says how many of today's habits are done (“2 of 3 done today”), and every habit has a card:

- the **circle** on the left checks the habit off for today; a second click undoes it. A right click or a long press opens a menu: **Done today**, **Skip today** — an excused day that doesn't break the streak (illness, travel) —, **No check today**, **Open its definition** (the page where the habit is written, at its line) and **Open today's journal**. The card's **“⋯”** button has the same menu;
- next to the name is the **schedule** in words;
- a flame shows the **streak** (how many times in a row it worked), the longest streak, the **completion rate** in percent, and for “N times a week” habits the week's progress, e.g. “2 of 3 this week”;
- the **month calendar**: green days are done, red ones missed, crossed-out ones skipped, a day the habit is due has a thin outline and today a ring. Clicking a past day checks it off or undoes the check (when you forgot to enter yesterday); a right click or a long press on a day offers done, skipped (no streak lost), no check, that day's journal and the habit's definition. The arrows above the cards (or ← and →, PgUp and PgDn) change the month, and **This month** comes back.

Every check-off from the view can be undone with the **Undo** button in the notification. A habit whose schedule Brulion doesn't understand, or one written twice, has a card that says so, with a link to where it is written.

## New habit
The **Add habit** button (or the N key in the view) asks for a name and how often — “every day”, “mon, wed, fri”, “3 times a week”; left empty, it is every day. When Brulion doesn't understand the schedule, or a habit of that name exists already, it says so and asks again, with what you typed still there. The habit goes onto the page with your first habit, and when there is none yet — onto a new page “Habits”; the notification's **Open** button takes you there. When you add a habit you deleted before, and its lines still stand in a note, the Habits view changes those to the new schedule and takes out their `start::`, instead of adding the habit a second time. In a page’s front matter only the value changes: when the page has a `start:` or a comment there that would be in the way, or the schedule is written as a list, it stays as it is and the habit keeps what you chose.

You can also write a habit yourself, in any note: it is a list item with a `habit::` property (or `nawyk::`), whose value is the schedule. For example, these three items are real habits of this notebook — take a look at the Habits view:

- Meditation
  habit:: every day
- Running #health
  habit:: mon, wed, fri
- Reading
  habit:: 3 times a week

The name is the item's text (tags and link brackets don't count, and neither does letter case). You make a whole page a habit by adding `habit: every day` to its YAML front matter — the name is then the page's title. A `start::` property with a date (`start:: 2026-11-01`) says when to start counting; without it, counting starts on the first day with a check of any state (including an open `[ ]` from a journal template or a partial number), and clearing the earliest tick does not move the start.

## Schedules
| Notation | When |
|---|---|
| `every day`, `daily`, `every 2 days` | every day, every other day |
| `mon, wed, fri`, `monday and thursday`, `every weekday` | on these days of the week |
| `every 2 weeks on Monday` | every other Monday |
| `every month on the 15th`, `every month on the last` | on that day of the month |
| `3 times a week`, `once a week`, `twice a month`, `every week` | any days, as long as it's that many times a week (month) |

Polish and German notations are understood too: `codziennie`, `pn, śr, pt`, `3 razy w tygodniu`; `täglich`, `Mo, Mi, Fr`, `3-mal pro Woche`. A schedule Brulion doesn't understand (e.g. “every other tuesday”) isn't counted by the card — it shows a warning so you can fix it.

## Checking off in the journal
A check-off is a task in the journal with the `#habit` tag (or `#nawyk`) and the habit's name:

```markdown
- [x] Meditation #habit ✅ 2026-11-03
- [-] Running #habit ❌ 2026-11-03
- [ ] Reading #habit
```

`[x]` is done, `[-]` (cancelled) — skipped, and `[ ]` — not yet. The Habits view writes exactly such lines — it ticks the day's line of the habit when there is one, else adds `- [x] Meditation #habit ✅` with today's date next to the day's other check-offs —, but you can write and tick them yourself in the journal — they count the same. When one day has two journal notes (a copy a sync left, say), the check-offs of both count, and the view looks at both before it writes. It's handy to add your habits to the journal template (see [[Journal, calendar and templates|Journal, calendar and templates]]): every new day then starts with a list of `- [ ] Meditation #habit` to check off, and the first tick in the view, which makes the day's note, ticks the line from the template.

The view follows the note: a check-off you delete or open again in the journal is gone from the view as well, also when another program or a sync changed the note. A day ticked in an older version of Brulion, which didn't write to the journal, stays done even when its note has the line open or skipped (`[-]`); to take it back, click the day in the view. When you delete, rename or move a day's note in Brulion, its check-offs stay in the view. A day whose note is encrypted keeps its check-offs, and you can still change them in the view: Brulion keeps them in the notebook's own file `.brulion/habits.json`, which is not encrypted. When that file is damaged, Brulion leaves it as it is and changes no habit until you restore the file from a backup or rename it.

## How the streak is counted
- For habits on specific days only those days count. A day on which the habit was scheduled but not checked off — including a day **without a journal note** — breaks the streak. Today doesn't break it while it lasts.
- For “N times a week” habits whole weeks (months) count: a week with at least N check-offs extends the streak. Every skipped day lowers the required number by one. The first, incomplete week counts only if it succeeded.
- Skipped days (`[-]`) don't break the streak and don't lower the completion rate.
- An extra check-off on a day the habit wasn't scheduled shows in the calendar but doesn't change the streak.

> [!tip] From the command line
> `brulion-cli habit list` shows your habits with their streaks, and `brulion-cli habit tick Meditation` checks a habit off for today — see [[Command line and AI agents|Command line and AI agents]].
