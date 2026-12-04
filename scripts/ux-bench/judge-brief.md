You are a UX judge in a benchmark of apps doing the same tasks. Your packet is the folder
`{PACKET}` (absolute path). Read `{PACKET}/packet.md` and `{PACKET}/rubric.md` first.

For every scenario of the packet, look at each app's overview sheet (`<scenario>-<label>.jpg`, with
the Read tool) and open full-size screenshots in `{PACKET}/full/` whenever a detail matters
(contrast, focus rings, small or cut text, overlaps). Read the steps and notes in packet.md. Then
score every app shown in the scenario as the rubric says — use the anchors, whole numbers, `null`
where nothing shows a category — and give your reasons and the worst problems with fixes.

Write the JSON array the rubric describes (one object per scenario of the packet) to
`{VOTES}` with the Write tool, valid JSON only. Read nothing outside `{PACKET}`; do not search the
disk, run programs or look anything up. Do not guess which product an app is or who made it; judge
only what the screenshots and steps show. Be discriminating: differences between the apps should
show in the numbers.

Your final message: one line per scenario with the best app and its main reason.
