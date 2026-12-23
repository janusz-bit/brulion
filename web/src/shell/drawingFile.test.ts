import { describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { drawingFormatOf, drawingPathIn, drawingSaveTarget, type DrawingFormat } from './drawingFile';

describe('drawingPathIn', () => {
  it.each<[DrawingFormat, string, string | null, string]>([
    // A new drawing: the format chosen gives the ending, a bare name goes into assets/.
    ['svg', 'Żółw', null, 'assets/Żółw.svg'],
    ['svg', 'assets/Żółw.excalidraw.md', null, 'assets/Żółw.svg'],
    ['svg', 'Szkice/Żółw.svg', null, 'assets/Szkice/Żółw.svg'],
    ['excalidraw', ' Żółw ', null, 'assets/Żółw.excalidraw.md'],
    ['excalidraw', 'assets/Żółw.svg', null, 'assets/Żółw.excalidraw.md'],
    ['excalidraw', '/Żółw.excalidraw', null, 'assets/Żółw.excalidraw'],
    ['excalidraw', 'Szkice/Żółw', null, 'Szkice/Żółw.excalidraw.md'],
    // A path that leads out of the notebook is the shell's to refuse, with a reason.
    ['excalidraw', '../Żółw', null, '../Żółw.excalidraw.md'],
    // The file it came from, as it is; the other Excalidraw ending is another file.
    ['svg', 'assets/Żółw.SVG', 'assets/Żółw.SVG', 'assets/Żółw.SVG'],
    ['excalidraw', 'Żółw.excalidraw', 'Żółw.excalidraw', 'Żółw.excalidraw'],
    ['excalidraw', 'Szkice/Żółw.EXCALIDRAW', 'Szkice/Żółw.EXCALIDRAW', 'Szkice/Żółw.EXCALIDRAW'],
    ['excalidraw', 'Szkice/Żółw.excalidraw.md', 'Szkice/Żółw.excalidraw', 'Szkice/Żółw.excalidraw.md'],
    // The SVG chosen, then its own format again.
    ['svg', 'Szkice/Żółw.excalidraw', 'Szkice/Żółw.excalidraw', 'assets/Szkice/Żółw.svg'],
    ['excalidraw', 'assets/Szkice/Żółw.svg', 'Szkice/Żółw.excalidraw', 'Szkice/Żółw.excalidraw'],
    ['excalidraw', 'assets/Żółw.svg'.normalize('NFD'), 'Żółw.excalidraw', 'Żółw.excalidraw'],
    ['excalidraw', 'assets/Ogród.svg', 'Szkice/Żółw.excalidraw', 'assets/Ogród.excalidraw.md'],
    // Another name for one in no folder stays beside it.
    ['excalidraw', 'Żółw 2.excalidraw.md', 'Żółw.excalidraw.md', 'Żółw 2.excalidraw.md'],
    ['excalidraw', 'Żółw 2', 'Szkice/Żółw.excalidraw.md', 'assets/Żółw 2.excalidraw.md'],
  ])('%s, "%s" of %s: %s', (format, typed, from, path) => {
    expect(drawingPathIn(format, typed, from)).toBe(path);
  });

  it('gives a drawing without a name one by the clock', () => {
    expect(drawingPathIn('excalidraw', ' ', null)).toMatch(/^assets\/drawing-\d{14}\.excalidraw\.md$/);
    expect(drawingPathIn('svg', 'assets/.excalidraw', null)).toMatch(/^assets\/drawing-\d{14}\.svg$/);
    expect(drawingPathIn('svg', '', null, 'sketch')).toMatch(/^assets\/sketch-\d{14}\.svg$/);
    expect(drawingPathIn('excalidraw', '', 'Żółw.excalidraw')).toMatch(/^drawing-\d{14}\.excalidraw\.md$/);
  });

  it('puts a drawing without a name into the folder typed', () => {
    expect(drawingPathIn('excalidraw', 'Szkice z łąki/', null)).toMatch(
      /^Szkice z łąki\/drawing-\d{14}\.excalidraw\.md$/,
    );
    expect(drawingPathIn('excalidraw', 'Szkice/.excalidraw', null, 'sketch')).toMatch(
      /^Szkice\/sketch-\d{14}\.excalidraw\.md$/,
    );
    expect(drawingPathIn('svg', 'Szkice/', null)).toMatch(/^assets\/Szkice\/drawing-\d{14}\.svg$/);
    expect(drawingPathIn('svg', 'assets/', null)).toMatch(/^assets\/drawing-\d{14}\.svg$/);
  });
});

it('tells the format of a file by its last ending', () => {
  expect(['a.excalidraw', 'a.Excalidraw.MD'].map(drawingFormatOf)).toEqual(['excalidraw', 'excalidraw']);
  expect(['a.svg', 'a.excalidraw.svg', '.excalidraw/a.svg'].map(drawingFormatOf)).toEqual(['svg', 'svg', 'svg']);
});

it('saves into the file the work came from, its ending written in either case', () => {
  const from = { path: 'Szkice/Żółw.Excalidraw.md', hash: 'h' };
  expect(drawingSaveTarget('Szkice/Żółw.excalidraw.md'.normalize('NFD'), from)).toEqual({
    path: from.path,
    expectedHash: 'h',
  });
  expect(drawingSaveTarget('Szkice/Żółw.excalidraw', from)).toMatchObject({ onlyNew: true });
});

it('the mock takes the files the shell takes', async () => {
  const client = new BrulionClient(createMockTransport({ language: 'pl' }));
  const save = (path: string) =>
    client.call('drawing.save', { path, width: 10, height: 10, elements: [], onlyNew: true });
  for (const path of ['assets/Żółw 9.svg', 'Szkice/Żółw.excalidraw', 'Szkice/Żółw.excalidraw.md']) {
    expect((await save(path)).path).toBe(path);
    expect((await client.call('drawing.read', { path })).path).toBe(path);
  }
  for (const path of ['Szkice/Żółw.svg', 'assets/Żółw', '../Żółw.excalidraw', '.trash/Żółw.excalidraw.md']) {
    await expect(save(path)).rejects.toMatchObject({ code: 'drawing_misplaced' });
  }
});
