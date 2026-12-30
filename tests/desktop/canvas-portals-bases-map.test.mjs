// Obsidian compatibility E2E tests in the real desktop app:
// 1. Advanced Canvas portals (`portal: true`, read-only miniature preview, click-through to the
//    target `.canvas`, `interdimensionalEdges`, missing/cycle/path-traversal guards, and lossless
//    save round-trip preserving Advanced Canvas metadata).
// 2. Bases `type: map` view (offline SVG world map with zero external network tiles, coordinates
//    from `[lat, lon]` and `latitude`/`longitude`, Polish diacritics, clickable pin popups, and
//    note click-through).
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const SUB_CANVAS = JSON.stringify(
  {
    nodes: [
      {
        id: 'g1',
        type: 'group',
        x: 20,
        y: 20,
        width: 520,
        height: 260,
        label: 'Strefa robocza',
        color: '5',
      },
      {
        id: 'k1',
        type: 'text',
        text: 'Blat dębowy\nOlejowanie',
        x: 48,
        y: 72,
        width: 190,
        height: 90,
        color: '4',
      },
      {
        id: 'k2',
        type: 'text',
        text: 'Oświetlenie LED',
        x: 300,
        y: 72,
        width: 200,
        height: 90,
        color: '3',
      },
    ],
    edges: [{ id: 'ke1', fromNode: 'k1', fromSide: 'right', toNode: 'k2', toSide: 'left' }],
  },
  null,
  '\t',
);

const MAIN_CANVAS = JSON.stringify(
  {
    metadata: { advancedCanvas: true },
    nodes: [
      {
        id: 'p-ok',
        type: 'file',
        file: 'Plany/Kuchnia.canvas',
        portal: true,
        x: 40,
        y: 40,
        width: 440,
        height: 290,
        interdimensionalEdges: [
          {
            id: 'ie1',
            fromNode: 'acportal||p-ok||k2',
            fromSide: 'right',
            toNode: 'n-zakupy',
            toSide: 'left',
            label: 'materiały — żółć',
          },
        ],
      },
      {
        id: 'n-zakupy',
        type: 'text',
        text: '# Lista zakupów\n\n- [ ] Olej do drewna',
        x: 560,
        y: 50,
        width: 240,
        height: 130,
        color: '2',
      },
      {
        id: 'p-missing',
        type: 'file',
        file: 'Plany/Brakująca.canvas',
        portal: true,
        x: 560,
        y: 220,
        width: 240,
        height: 110,
      },
      {
        id: 'p-cycle',
        type: 'file',
        file: 'Projekt.canvas',
        portal: true,
        x: 40,
        y: 360,
        width: 240,
        height: 110,
      },
      {
        id: 'p-traversal',
        type: 'file',
        file: '../../etc/passwd.canvas',
        portal: true,
        x: 320,
        y: 360,
        width: 240,
        height: 110,
      },
    ],
    edges: [],
  },
  null,
  '\t',
);

test('Advanced Canvas portals render mini-previews, guards, interdimensionalEdges, navigate, and save losslessly', async () => {
  const app = await session.app();
  const vault = await app.vault();
  fs.mkdirSync(path.join(vault, 'Plany'), { recursive: true });
  fs.writeFileSync(path.join(vault, 'Plany', 'Kuchnia.canvas'), SUB_CANVAS);
  const mainFile = path.join(vault, 'Projekt.canvas');
  fs.writeFileSync(mainFile, MAIN_CANVAS);

  await until(
    () => app.control.call('open', { ref: 'Projekt.canvas' }).then(() => true, () => false),
    'Projekt.canvas indexed and opened',
  );
  await app.waitFor({ objectName: 'canvas-board' }, 20_000);
  await app.waitFor({ objectName: 'canvas-portal-p-ok' }, 15_000);

  assert.ok(
    await app.exists({ objectName: 'canvas-portal-preview-p-ok' }),
    'live read-only mini preview of target canvas',
  );
  assert.ok(
    await app.exists({ objectName: 'canvas-interdimensional-edge-label-ie1' }),
    'interdimensional edge label pill',
  );
  assert.ok(
    await app.exists({ text: 'materiały — żółć', exact: true }),
    'interdimensional edge Polish label text',
  );
  assert.ok(
    await app.exists({ objectName: 'canvas-portal-fallback-p-missing' }),
    'missing target portal fallback card',
  );
  assert.ok(
    await app.exists({ objectName: 'canvas-portal-fallback-p-cycle' }),
    'self-cycle portal fallback card',
  );
  assert.ok(
    await app.exists({ objectName: 'canvas-portal-fallback-p-traversal' }),
    'path-traversal portal fallback card',
  );

  // Add a card and save to confirm Advanced Canvas fields survive canvas.save losslessly.
  await app.click({ text: 'Dodaj kartę', type: 'button' });
  await app.waitFor({ text: 'Nowa karta' }, 10_000);
  await app.click({ text: 'Zapisz', type: 'button' });
  await until(
    () => fs.readFileSync(mainFile, 'utf8').includes('Nowa karta'),
    'saved canvas written to disk',
  );
  const parsed = JSON.parse(fs.readFileSync(mainFile, 'utf8'));
  assert.equal(parsed.metadata?.advancedCanvas, true, 'root metadata preserved');
  const savedPortal = parsed.nodes?.find((n) => n.id === 'p-ok');
  assert.equal(savedPortal?.portal, true, 'portal flag preserved');
  assert.equal(
    savedPortal?.interdimensionalEdges?.[0]?.id,
    'ie1',
    'interdimensionalEdges preserved',
  );

  // Click through the portal header button to open the referenced target canvas.
  await app.click({ objectName: 'canvas-portal-open-p-ok' });
  await app.waitFor({ objectName: 'canvas-node-k1' }, 15_000);
  assert.ok(await app.exists({ text: 'Oświetlenie LED' }), 'target canvas cards rendered');
});

test('Bases map view renders offline pins with Polish diacritics, popups, and opens notes', async () => {
  const app = await session.app();
  const vault = await app.vault();

  await app.writeNote(
    'Miejsca/Warszawa.md',
    '---\ntags: [podróż]\ncoordinates: [52.2297, 21.0122]\nkraj: Polska\nopis: Stolica nad Wisłą\nkolor: "#ff7a66"\n---\n# Warszawa\n\nStare Miasto.\n',
  );
  await app.writeNote(
    'Miejsca/Łódź.md',
    '---\ntags: [podróż]\nlatitude: 51.7592\nlongitude: 19.4560\nkraj: Polska\nopis: Ulica Piotrkowska\nkolor: "#f2b33d"\n---\n# Łódź\n\nManufaktura.\n',
  );
  await app.writeNote(
    'Miejsca/BezWspółrzędnych.md',
    '---\ntags: [podróż]\ncoordinates: "niepoprawne"\nkraj: Polska\n---\n# Bez współrzędnych\n',
  );

  const baseYaml = [
    'filters:',
    '  and:',
    '    - file.hasTag("podróż")',
    'views:',
    '  - type: map',
    '    name: Mapa podróży',
    '    markerColor: note.kolor',
    '    order:',
    '      - file.name',
    '      - kraj',
    '      - opis',
    '',
  ].join('\n');
  fs.writeFileSync(path.join(vault, 'Podróże.base'), baseYaml);

  await until(
    () => app.control.call('open', { ref: 'Podróże.base' }).then(() => true, () => false),
    'Podróże.base indexed and opened',
  );
  await app.waitFor({ objectName: 'bases-view' }, 20_000);
  await app.waitFor({ objectName: 'base-map-view' }, 15_000);
  await app.waitFor({ objectName: 'base-map-svg' }, 10_000);

  assert.ok(
    await app.exists({ text: 'Pinezki: 2 z 3' }),
    '2 of 3 notes plotted as pins',
  );
  assert.ok(
    await app.exists({ objectName: 'base-map-chip-Miejsca/Warszawa.md' }),
    'Warszawa pin plotted',
  );
  assert.ok(await app.exists({ objectName: 'base-map-chip-Miejsca/Łódź.md' }), 'Łódź pin plotted');
  assert.equal(
    await app.exists({ objectName: 'base-map-chip-Miejsca/BezWspółrzędnych.md' }),
    false,
    'invalid coordinates note excluded from pins',
  );

  // Select Łódź pin via the chip strip (reliable hit target even when pins cluster closely).
  await app.click({ objectName: 'base-map-chip-Miejsca/Łódź.md' });
  await app.waitFor({ objectName: 'base-map-popup' }, 10_000);
  assert.ok(await app.exists({ text: '51.7592° N, 19.4560° E' }), 'formatted coordinates in popup');
  assert.ok(await app.exists({ text: 'Ulica Piotrkowska' }), 'note property shown in popup');

  // Click through to open the note in the real editor.
  await app.click({ objectName: 'base-map-popup-open' });
  await app.waitFor({ text: 'Manufaktura.' }, 15_000);
});
