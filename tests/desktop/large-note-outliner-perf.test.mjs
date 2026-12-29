// Opening, clicking, and editing a 500-block note packed with wikilinks while bundled Hunspell
// spellchecking is active must stay fast and responsive (no per-block sequential `spell.check` IPC
// storm, no O(links × pages) store churn, and no derived-refresh pileup after Enter + typing).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp(
  { after, afterEach },
  { setup: true, env: { BRULION_SPELL_BUNDLED_ONLY: '1' } },
);

const LINK_TARGETS = Array.from({ length: 15 }, (_, i) =>
  i === 0 ? 'Żółw i gęś' : `Łąka projektu ${String(i).padStart(2, '0')}`,
);

const FIRST_BLOCK = 'Pierwszy akapit o żółwiu i gęsi z linkiem [[Żółw i gęś]]';
const INSERTED_LINE = 'Zażółć gęślą jaźń — nowy wiersz po Enterze';

function build500BlockNote() {
  const lines = [`- ${FIRST_BLOCK}`];
  for (let i = 1; i < 500; i += 1) {
    const targetA = LINK_TARGETS[i % LINK_TARGETS.length];
    const targetB = LINK_TARGETS[(i + 5) % LINK_TARGETS.length];
    const suffix = i % 50 === 0 ? ' oraz bląd do sprawdzenia' : '';
    lines.push(
      `- Wiersz ${i}: notatka o żółwiu [[${targetA}]] oraz [[${targetB}]]${suffix}`,
    );
  }
  return `${lines.join('\n')}\n`;
}

test('a 500-block note with wikilinks opens, focuses a block, and saves Enter + typing without IPC stalls', async () => {
  const app = await session.app();
  for (const title of LINK_TARGETS) {
    await app.writeNote(`${title}.md`, `# ${title}\n\n- Cel odnośnika z polskimi znakami ąćęłńóśźż\n`);
  }
  const file = await app.writeNote('Duża notatka z linkami.md', build500BlockNote());

  // 1. Open the 500-block note and wait until first text renders and the app settles.
  const openStarted = Date.now();
  await app.control.call('open', { ref: 'Duża notatka z linkami' });
  await app.waitFor({ route: { view: 'page', path: 'Duża notatka z linkami.md' } });
  const firstSpan = await app.restingBox({
    text: 'Pierwszy akapit o żółwiu i gęsi z linkiem ',
    exact: false,
    type: 'span',
  });
  await app.idle();
  const openMs = Date.now() - openStarted;
  assert.ok(openMs < 15_000, `opening 500-block note with links took ${openMs} ms`);

  // The shell stays responsive right after open (no queued per-block spell.check storm).
  const stateStarted = Date.now();
  await app.state();
  assert.ok(
    Date.now() - stateStarted < 5_000,
    `state check after open took ${Date.now() - stateStarted} ms`,
  );

  // 2. Click the first plain-text word of block 0 (away from the trailing wikilink and safely
  //    inside `.block-content`, not past the text into the centered sheet's right margin).
  const clickStarted = Date.now();
  await app.click({
    x: firstSpan.x + 8,
    y: firstSpan.y + Math.min(10, Math.round(firstSpan.height / 2)),
  });
  await app.blockEditor(FIRST_BLOCK);
  const clickMs = Date.now() - clickStarted;
  assert.ok(clickMs < 10_000, `clicking block 0 in 500-block note took ${clickMs} ms`);

  // 3. Press Enter to split/create a new block, type Polish text, and commit with Escape.
  const editStarted = Date.now();
  await app.key('End');
  await app.key('Enter');
  await app.type(INSERTED_LINE);
  await app.key('Escape');
  await until(
    () => fs.readFileSync(file, 'utf8').includes(`- ${INSERTED_LINE}\n`),
    'the typed block after Enter is persisted to disk',
    15_000,
  );
  const editMs = Date.now() - editStarted;
  assert.ok(editMs < 15_000, `Enter + typing + save in 500-block note took ${editMs} ms`);

  const saved = fs.readFileSync(file, 'utf8');
  assert.ok(saved.includes(`- ${FIRST_BLOCK}\n`), 'block 0 text remains intact');
  assert.ok(saved.includes(`- ${INSERTED_LINE}\n`), 'inserted Polish block is saved intact');
  assert.ok(saved.includes('- Wiersz 499:'), 'the 500th block remains intact');
});
