import { describe, expect, it } from 'vitest';
import type { EditorBlock } from '@/rpc';
import {
  addBlockerCommand,
  buildDependencyCandidates,
  normalizeTaskStatus,
  removeBlockerCommand,
} from './taskDependencies';

const block = (extra: Partial<EditorBlock>): EditorBlock => ({
  id: 'blk-1',
  indent: 0,
  text: 'Zażółcić gęślą jaźń',
  ...extra,
});

describe('normalizeTaskStatus', () => {
  it('reads the keyword, case-insensitively, and falls back to done or todo', () => {
    expect(normalizeTaskStatus(block({ taskStatus: 'WAITING' }))).toBe('waiting');
    expect(normalizeTaskStatus(block({ taskStatus: 'later' }))).toBe('later');
    expect(normalizeTaskStatus(block({ taskStatus: 'nieznany', done: true }))).toBe('done');
    expect(normalizeTaskStatus(block({}))).toBe('todo');
  });
});

describe('buildDependencyCandidates', () => {
  it('lists the task blocks only, with their ids, blockers and the page they are on', () => {
    const candidates = buildDependencyCandidates(
      [
        block({ id: 'blk-1', isTask: true, taskId: 'zazolc', dependsOn: ['zolw'], blocked: true }),
        block({ id: 'blk-2', text: 'zwykły akapit' }),
        block({ id: 'blk-3', isTask: true, text: '', taskStatus: 'doing' }),
      ],
      'Żółw — łódź',
      '(pusty blok)',
    );
    expect(candidates).toEqual([
      {
        blockId: 'blk-1',
        taskId: 'zazolc',
        title: 'Zażółcić gęślą jaźń',
        pageTitle: 'Żółw — łódź',
        status: 'todo',
        dependsOn: ['zolw'],
        blocked: true,
      },
      {
        blockId: 'blk-3',
        taskId: '',
        title: '(pusty blok)',
        pageTitle: 'Żółw — łódź',
        status: 'doing',
        dependsOn: [],
        blocked: undefined,
      },
    ]);
  });
});

describe('the dependency commands', () => {
  it('add names the blocker and its block, so that a task without an id gets one', () => {
    const candidate = {
      blockId: 'blk-9',
      taskId: 'gęś',
      title: 'Gęś',
      pageTitle: 'P',
      status: 'todo' as const,
      dependsOn: [],
    };
    expect(addBlockerCommand('blk-1', candidate)).toEqual({
      type: 'setBlockDependency',
      blockId: 'blk-1',
      action: 'add',
      dependencyId: 'gęś',
      targetBlockId: 'blk-9',
    });
  });

  it('remove names the blocker alone', () => {
    expect(removeBlockerCommand('blk-1', 'zolw')).toEqual({
      type: 'setBlockDependency',
      blockId: 'blk-1',
      action: 'remove',
      dependencyId: 'zolw',
    });
  });
});
