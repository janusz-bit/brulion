import { describe, expect, it } from 'vitest';
import type { EditorBlock } from '@/rpc';
import { cycleBlockList, cycleSourceLine, stripLeadingListMarkers } from './mobileListStyle';

function block(line: number, indent = 0, extra: Partial<EditorBlock> = {}): EditorBlock {
  return { id: `blk-${line}`, text: '', kind: 'listItem', indent, line, ...extra };
}

describe('cycleBlockList', () => {
  it('keeps CRLF and moves the children and continuation lines with a wider marker', () => {
    const source = '- Zakupy żółć\r\n  dalej\r\n  - ser\r\n\t- masło\r\n- koniec\r\n';
    const blocks = [block(0, 0, { hasChildren: true }), block(2, 1), block(3, 1), block(4)];
    const numbered = cycleBlockList(source, blocks, 0, false)!;
    expect(numbered.source).toBe('1. Zakupy żółć\r\n   dalej\r\n   - ser\r\n\t- masło\r\n- koniec\r\n');
    expect(cycleBlockList(numbered.source, blocks, 0, false)!.source).toBe(source);
  });

  it('numbers after the ordered sibling above, past its children', () => {
    const blocks = [
      block(0, 0, { listMarker: '2.' }),
      block(1, 1),
      block(2, 0, { listMarker: '-' }),
    ];
    expect(cycleBlockList('2. a\n   - b\n- ć', blocks, 2, false)!.source).toBe(
      '2. a\n   - b\n3. ć',
    );
  });

  it('sets a paragraph apart from the items around it', () => {
    const blocks = [block(0), block(1), block(2)];
    const cycle = cycleBlockList('- a\n1. ęą\n- c', blocks, 1, true)!;
    expect(cycle).toEqual({ source: '- a\n\nęą\n\n- c', line: 2, listed: false });
  });

  it('keeps a task, a nested item and an outline block in a list', () => {
    const task = [block(0, 0, { isTask: true })];
    expect(cycleBlockList('1. [ ] Kupić', task, 0, true)!.source).toBe('- [ ] Kupić');
    const nested = [block(0, 0, { hasChildren: true }), block(1, 1)];
    expect(cycleBlockList('- a\n  1. b', nested, 1, true)!.source).toBe('- a\n  - b');
    expect(cycleBlockList('1. a', [block(0)], 0, false)!.source).toBe('- a');
  });

  it('cleans up a doubled marker left in a note', () => {
    expect(cycleBlockList('- - Kupić żółty ser', [block(0)], 0, false)!.source).toBe(
      '1. Kupić żółty ser',
    );
  });

  it('leaves code, tables and blocks without a known line alone', () => {
    expect(cycleBlockList('```\nx\n```', [block(0, 0, { kind: 'code' })], 0, true)).toBeNull();
    expect(cycleBlockList('| a |', [block(0, 0, { kind: 'table' })], 0, true)).toBeNull();
    expect(cycleBlockList('- a', [block(0, 0, { line: undefined })], 0, true)).toBeNull();
  });
});

describe('list markers', () => {
  it('cycles a source line, keeping its indentation', () => {
    expect(cycleSourceLine('  * żółw')).toBe('  1. żółw');
    expect(cycleSourceLine('  1) żółw')).toBe('  żółw');
    expect(cycleSourceLine('  żółw')).toBe('  - żółw');
  });

  it('strips markers typed at the start of a text only', () => {
    expect(stripLeadingListMarkers('- - 3. a - b')).toEqual({ text: 'a - b', number: null });
    expect(stripLeadingListMarkers('3. a')).toEqual({ text: 'a', number: 3 });
    expect(stripLeadingListMarkers('-5 °C w Łodzi')).toEqual({
      text: '-5 °C w Łodzi',
      number: null,
    });
  });
});
