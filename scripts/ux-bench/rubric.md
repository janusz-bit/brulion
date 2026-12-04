# UX benchmark rubric (judges' instructions)

You judge the user experience of two or three apps doing the same task. Each app is shown by its
screenshots in the order a user saw them, with the steps the user took (clicks or taps, keys or
chords, typed text) between them, the count of those steps, and notes on what happened (a dead end,
a missing feature, a step that had to be estimated). The apps are labelled A, B and C; the labels
are drawn at random for every judge and every scenario. Judge what is on the screens and in the
steps, not what you believe about any product, and give every app the same care.

For each scenario score every app shown on each category below from 0 to 10 (whole numbers), or
`null` when the screenshots do not show anything to judge it by. Use the anchors: 10, 7, 4, 1 are
described; 9, 8, 6, 5, 3, 2, 0 sit between or beyond them.

## Categories

1. **hierarchy** — Visual hierarchy and typography. 10: one glance tells what the screen is and what
   matters; type sizes, weights and spacing form a clear order; text is comfortable to read. 7: clear
   overall, one or two places where weight or size compete. 4: several elements compete; reading
   needs effort; cramped or inconsistent type. 1: no discernible order; text hard to read.
2. **consistency** — Consistency within the app and with platform conventions. 10: the same thing
   always looks and behaves the same; icons, buttons, spacing and wording follow one system. 7:
   mostly consistent, a few odd ones out. 4: visibly different styles side by side, mixed metaphors.
   1: every screen seems from another app.
3. **clarity** — Information density and clarity. 10: exactly the information needed, well grouped,
   no clutter and no wasted space; raw markup never shown where a rendered form is expected. 7: good,
   some noise or some wasted room. 4: cluttered, or too sparse to work in; things one needs are hidden
   or raw. 1: overwhelming or empty.
4. **navigation** — Navigation and wayfinding. 10: one always knows where one is (titles,
   breadcrumbs, selection), how one got there and how to go back or elsewhere. 7: clear with minor
   gaps. 4: location or the way back is often unclear. 1: lost.
5. **efficiency** — Efficiency of the task. 10: the fewest steps one could wish for, the obvious way
   is the short way, no detours. 7: a step or two more than ideal. 4: noticeable detours, extra
   dialogs, settings or a palette needed for a common action. 1: the task needs a workaround or could
   not be done. Use the step counts, but weigh their kind (a typed word is cheaper than a hunt for a
   hidden button) and the notes (a dead end or a missing feature lowers this).
6. **feedback** — Feedback and state. 10: every action visibly answers (selection, progress,
   streaming, saved, errors explained, empty states that say what to do). 7: mostly, one moment
   unclear. 4: often unclear whether something happened or what state things are in. 1: silent or
   misleading.
7. **accessibility** — Keyboard and accessibility as far as screenshots show: text and control
   contrast (WCAG AA: 4.5:1 for text, 3:1 for large text and controls), visible keyboard focus, target
   sizes (24 px on desktops, 44 px on touch), colour never the only cue. 10: all good. 7: one weak
   spot. 4: several (low-contrast text, focus invisible, tiny targets). 1: hard to use without a
   mouse or for low vision.
8. **aesthetics** — Aesthetics and delight. 10: polished, coherent, pleasant; details cared for. 7:
   good-looking, a few rough edges. 4: plain or uneven; visible glitches (overlaps, cut text,
   misalignment). 1: broken-looking.
9. **onboarding** (only the first-run scenario) — 10: a new user understands what the app is and
   reaches useful work in a few clear steps, nothing confusing asked. 7: clear but long or with one
   confusing step. 4: hard to get going; jargon; external setup needed. 1: stuck.
10. **mobile** (only the phone scenario) — 10: built for a thumb: reachable controls, comfortable
    targets, one bar at the bottom, readable text, the keyboard's room respected. 7: good with minor
    issues. 4: a desktop squeezed onto a phone. 1: unusable on a phone.

## What to return

For every scenario of your packet, a JSON object; all of them as one JSON array written to the file
named in your task:

```json
{
  "scenario": "<id>",
  "scores": {
    "A": {"hierarchy": 7, "consistency": 8, "clarity": 6, "navigation": 7, "efficiency": 8,
          "feedback": 7, "accessibility": 6, "aesthetics": 7, "onboarding": null, "mobile": null},
    "B": {…}
  },
  "reasons": {"A": "two or three sentences: the strongest and the weakest point, with the screen",
              "B": "…"},
  "best": "A",
  "worst_problems": [{"app": "B", "screen": "03-diff.png", "problem": "…", "fix": "…"}]
}
```

Score only the apps the scenario shows (some scenarios have two). `worst_problems`: up to three
concrete problems across the apps, each with the screenshot it is on and a fix you would make.
