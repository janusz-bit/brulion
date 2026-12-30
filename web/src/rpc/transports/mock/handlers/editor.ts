import type {
  BlockPaste,
  PageDetail,
  ReplacedBlock,
  RpcParams,
} from '../../../protocol';
import { cloneBlocks, blockChanges, recomputeBlockMeta, findSubtreeEnd, blocksToMarkdown, markdownToBlocks } from '../blocks';
import { computeMockRichBlocks } from '../richBlocks';
import { RpcCallError } from '../../../client';
import type { MockContext, MockHandlerMap } from '../types';

export type EditorMethod =
  | 'editor.open'
  | 'editor.blocks'
  | 'editor.command'
  | 'editor.blockRefs'
  | 'editor.headings'
  | 'editor.pasteHtml'
  | 'editor.inputRule'
  | 'vim.feed'
  | 'vim.reset'
  | 'table.mutate'
  | 'table.exportCsv';

export function createEditorHandlers(ctx: MockContext): Pick<MockHandlerMap, EditorMethod> {
  return {
    'editor.open': (params) => {
    const p = params as RpcParams<'editor.open'>;
    const { unwritten: _unwritten, ...page } = ctx.getPageOrUnwrittenDay(p.pageId);
    if (p.mode && p.mode !== page.mode) {
      ctx.pages.set(page.id, { ...page, mode: p.mode });
    }
    const current = ctx.getPageOrUnwrittenDay(p.pageId);
    return {
      pageId: current.id,
      mode: current.mode,
      blocks: current.blocks.map((b) => ({ ...b })),
      source: current.content,
    };
    },

    'editor.blocks': (params) => {
    const p = params as RpcParams<'editor.blocks'>;
    const page = ctx.getPageOrUnwrittenDay(p.pageId);
    return {
      pageId: page.id,
      mode: page.mode,
      blocks: page.blocks.map((b) => ({ ...b })),
      source: page.content,
    };
    },

    'editor.command': (params) => {
    const p = params as RpcParams<'editor.command'>;
    const { unwritten: wasUnwritten, ...page } = ctx.getPageOrUnwrittenDay(p.pageId);
    let blocks = cloneBlocks(page.blocks);
    let mode = page.mode;
    let content = page.content;
    let draftKeptAs: string | undefined;
    let pasteFocus: { blockId: string; offset: number } | undefined;
    const cmd = p.command;

    if (cmd.type === 'undo') {
      const stack = ctx.undoStacks.get(page.id) ?? [];
      const previous = stack.pop();
      if (previous) {
        const redo = ctx.redoStacks.get(page.id) ?? [];
        redo.push({
          blocks: cloneBlocks(page.blocks),
          content: page.content,
          mode: page.mode,
        });
        ctx.redoStacks.set(page.id, redo);
        blocks = recomputeBlockMeta(previous.blocks);
        content = previous.content;
        mode = previous.mode;
      }
    } else if (cmd.type === 'redo') {
      const redo = ctx.redoStacks.get(page.id) ?? [];
      const nextSnap = redo.pop();
      if (nextSnap) {
        const stack = ctx.undoStacks.get(page.id) ?? [];
        stack.push({
          blocks: cloneBlocks(page.blocks),
          content: page.content,
          mode: page.mode,
        });
        ctx.undoStacks.set(page.id, stack);
        blocks = recomputeBlockMeta(nextSnap.blocks);
        content = nextSnap.content;
        mode = nextSnap.mode;
      }
    } else {
      const isUndoable = cmd.type !== 'toggleBlockFold' && cmd.type !== 'setMode';
      let mutated = false;

      // Mock only: the common shapes of Rust's `PasteMarkdown` (`editor.rs`). Lines of the
      // Markdown are blocks ("- " / "  - " list markers dropped, relative depth kept); one
      // line goes in as text (behind other text a plain paste keeps its dash); the first
      // joins the text before the caret, the text after it goes to the end of the last.
      const pasteIntoBlock = (
        idx: number,
        textNow: string,
        fromAt: number,
        toAt: number,
        markdown: string,
        plain: boolean,
      ) => {
        const anchor = blocks[idx]!;
        const from = Math.max(0, Math.min(textNow.length, fromAt));
        const to = Math.max(from, Math.min(textNow.length, toAt));
        const marker = /^(\s*)(?:[-*+]|\d{1,9}[.)])\s+(.*)$/;
        // As the shell reads it: blank lines part paragraphs; lines with list markers are
        // items; lines with none, with no blank line between them, are one text block.
        const items: Array<{ depth: number; text: string; marked: boolean }> = [];
        for (const chunk of markdown.replace(/\r\n?/g, '\n').replace(/\n+$/, '').split(/\n[ \t]*\n/)) {
          const lines = chunk.split('\n').filter((line) => line.trim().length > 0);
          if (lines.length === 0) continue;
          if (!lines.some((line) => marker.test(line))) {
            items.push({ depth: 0, text: lines.join('\n'), marked: false });
            continue;
          }
          for (const line of lines) {
            const m = marker.exec(line);
            items.push(
              m
                ? { depth: Math.floor(m[1]!.replace(/\t/g, '  ').length / 2), text: m[2]!, marked: true }
                : { depth: 0, text: line, marked: false },
            );
          }
        }
        const before = textNow.slice(0, from);
        const after = textNow.slice(to);
        if (items.length <= 1) {
          const one = items[0];
          const inserted = one ? (plain && one.marked && from > 0 ? markdown : one.text) : '';
          blocks[idx] = { ...anchor, text: `${before}${inserted}${after}` };
          pasteFocus = { blockId: anchor.id, offset: before.length + inserted.length };
        } else {
          blocks[idx] = { ...anchor, text: `${before}${items[0]!.text}` };
          let at = idx;
          for (const item of items.slice(1)) {
            at += 1;
            blocks.splice(at, 0, {
              id: ctx.nextId('blk'),
              indent: Math.min(6, anchor.indent + item.depth - items[0]!.depth),
              text: item.text,
              isTask: false,
              done: false,
            });
          }
          const last = blocks[at]!;
          pasteFocus = { blockId: last.id, offset: last.text.length };
          blocks[at] = { ...last, text: `${last.text}${after}` };
        }
      };

      const focusNewBlock = (idx: number, paste?: BlockPaste) => {
        const { id, text: own } = blocks[idx]!;
        pasteFocus = { blockId: id, offset: own.length };
        if (paste) pasteIntoBlock(idx, own, paste.at, paste.at, paste.markdown, paste.plain === true);
      };

      const removeBlock = (idx: number) => {
        const removed = blocks[idx]!;
        blocks.splice(idx, 1);
        for (let j = idx; j < blocks.length && blocks[j]!.indent > removed.indent; j += 1) {
          blocks[j] = { ...blocks[j]!, indent: Math.max(0, blocks[j]!.indent - 1) };
        }
      };
      const takeOut = (old: ReplacedBlock | undefined) => {
        const idx = blocks.findIndex((b) => b.id === old?.blockId && b.text === old.reads);
        if (idx >= 0) removeBlock(idx);
      };

      switch (cmd.type) {
        case 'appendBlock': {
          // As the shell: an empty text appends an empty block (a rich-text paste into the
          // add-a-block row pastes into it).
          const text = cmd.text.trim();
          {
            ctx.pushUndoSnapshot(page);
            takeOut(cmd.insteadOf);
            blocks.push({
              id: ctx.nextId('blk'),
              indent: Math.max(0, Math.min(6, cmd.indent ?? 0)),
              text,
              isTask: cmd.isTask ?? false,
              done: false,
              ticks: [{ kind: 'edit', label: 'edytujesz', description: 'Editing this block' }],
            });
            focusNewBlock(blocks.length - 1, cmd.paste);
            mutated = true;
          }
          break;
        }
        case 'updateBlock': {
          const index = blocks.findIndex((b) => b.id === cmd.blockId);
          const target = blocks[index];
          if (
            target &&
            cmd.baseText !== undefined &&
            target.text !== cmd.baseText &&
            target.text !== cmd.text
          ) {
            // The block changed under the typing (it no longer reads `baseText`): it stays
            // as it is, and what was typed becomes a block of its own below its subtree.
            ctx.pushUndoSnapshot(page);
            draftKeptAs = ctx.nextId('blk');
            blocks.splice(findSubtreeEnd(blocks, index) + 1, 0, {
              id: draftKeptAs,
              indent: target.indent,
              text: cmd.text,
              isTask: Boolean(target.isTask),
              done: false,
            });
            mutated = true;
          } else if (target && target.text !== cmd.text) {
            ctx.pushUndoSnapshot(page);
            blocks = blocks.map((b) =>
              b.id === cmd.blockId ? { ...b, text: cmd.text } : b,
            );
            mutated = true;
          }
          break;
        }
        case 'insertBlockAfter': {
          ctx.pushUndoSnapshot(page);
          takeOut(cmd.insteadOf);
          const idx = blocks.findIndex((b) => b.id === cmd.afterBlockId);
          const ref = idx >= 0 ? blocks[idx] : blocks[blocks.length - 1];
          const insertAt = idx >= 0 ? idx + 1 : blocks.length;
          blocks.splice(insertAt, 0, {
            id: ctx.nextId('blk'),
            indent: Math.max(0, Math.min(6, cmd.indent ?? ref?.indent ?? 0)),
            text: cmd.text ?? '',
            isTask: cmd.isTask ?? false,
            done: false,
          });
          focusNewBlock(insertAt, cmd.paste);
          mutated = true;
          break;
        }
        case 'insertBlockBefore': {
          const idx = blocks.findIndex((b) => b.id === cmd.beforeBlockId);
          if (idx < 0) throw new Error(`Block not found: ${cmd.beforeBlockId}`);
          ctx.pushUndoSnapshot(page);
          blocks.splice(idx, 0, {
            id: ctx.nextId('blk'),
            indent: Math.max(0, Math.min(6, cmd.indent ?? blocks[idx]!.indent)),
            text: cmd.text ?? '',
            isTask: cmd.isTask ?? false,
            done: false,
          });
          focusNewBlock(idx);
          mutated = true;
          break;
        }
        case 'splitBlock': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            ctx.pushUndoSnapshot(page);
            const current = blocks[idx]!;
            const clamped = Math.max(0, Math.min(current.text.length, cmd.offset));
            const before = current.text.slice(0, clamped);
            const after = current.text.slice(clamped);
            // (Mock only: code is what follows an odd number of fence lines.)
            const isLone = !current.text.includes('\n');
            const isOpen = (before.match(/^```/gm) ?? []).length % 2 === 1;
            if (isOpen && (!isLone || after.trim() === '')) {
              const text = isLone ? `${before}\n\n\`\`\`` : `${before}\n${after}`;
              blocks[idx] = { ...current, text };
              pasteFocus = { blockId: current.id, offset: clamped + 1 };
              mutated = true;
              break;
            }
            // (As the shell: at the start of a text the new block is an empty one above it.)
            const isAtStart = clamped === 0 && after !== '';
            if (!isAtStart) blocks[idx] = { ...current, text: before };
            const below = current.collapsed ? findSubtreeEnd(blocks, idx) + 1 : idx + 1;
            blocks.splice(isAtStart ? idx : below, 0, {
              id: ctx.nextId('blk'),
              indent: current.indent,
              text: isAtStart ? '' : after,
              isTask: Boolean(current.isTask),
              done: false,
            });
            mutated = true;
          }
          break;
        }
        case 'mergeWithPrevious': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx > 0) {
            ctx.pushUndoSnapshot(page);
            const prev = blocks[idx - 1]!;
            const curr = blocks[idx]!;
            blocks[idx - 1] = {
              ...prev,
              text: `${prev.text}${curr.text}`,
            };
            blocks.splice(idx, 1);
            // Keep descendants valid relative to previous block's indent
            const maxAllowed = prev.indent + 1;
            for (let j = idx; j < blocks.length; j += 1) {
              if (blocks[j]!.indent > curr.indent) {
                if (blocks[j]!.indent > maxAllowed) {
                  blocks[j] = { ...blocks[j]!, indent: maxAllowed };
                }
              } else {
                break;
              }
            }
            mutated = true;
          }
          break;
        }
        case 'deleteBlock': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            ctx.pushUndoSnapshot(page);
            if (blocks.length === 1) {
              blocks[0] = { ...blocks[0]!, text: '', isTask: false, done: false };
            } else {
              removeBlock(idx);
            }
            mutated = true;
          }
          break;
        }
        case 'indentBlock': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx > 0) {
            const prev = blocks[idx - 1]!;
            const curr = blocks[idx]!;
            const maxIndent = Math.min(6, prev.indent + 1);
            if (curr.indent < maxIndent) {
              ctx.pushUndoSnapshot(page);
              const end = findSubtreeEnd(blocks, idx);
              for (let j = idx; j <= end; j += 1) {
                blocks[j] = { ...blocks[j]!, indent: Math.min(6, blocks[j]!.indent + 1) };
              }
              if (prev.collapsed) {
                blocks[idx - 1] = { ...prev, collapsed: false };
              }
              mutated = true;
            }
          }
          break;
        }
        case 'outdentBlock': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0 && blocks[idx]!.indent > 0) {
            ctx.pushUndoSnapshot(page);
            const end = findSubtreeEnd(blocks, idx);
            for (let j = idx; j <= end; j += 1) {
              blocks[j] = { ...blocks[j]!, indent: Math.max(0, blocks[j]!.indent - 1) };
            }
            mutated = true;
          }
          break;
        }
        case 'moveBlock': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            const currIndent = blocks[idx]!.indent;
            const end = findSubtreeEnd(blocks, idx);
            const subtree = blocks.slice(idx, end + 1);

            if (cmd.direction === 'up' && idx > 0) {
              let targetIdx = idx - 1;
              while (targetIdx > 0 && blocks[targetIdx]!.indent > currIndent) {
                targetIdx -= 1;
              }
              if (blocks[targetIdx]!.indent === currIndent) {
                ctx.pushUndoSnapshot(page);
                blocks.splice(idx, subtree.length);
                blocks.splice(targetIdx, 0, ...subtree);
                mutated = true;
              }
            } else if (cmd.direction === 'down' && end < blocks.length - 1) {
              const nextStart = end + 1;
              if (blocks[nextStart]!.indent === currIndent) {
                const nextEnd = findSubtreeEnd(blocks, nextStart);
                ctx.pushUndoSnapshot(page);
                const nextSubtree = blocks.slice(nextStart, nextEnd + 1);
                blocks.splice(idx, subtree.length + nextSubtree.length, ...nextSubtree, ...subtree);
                mutated = true;
              }
            }
          }
          break;
        }
        case 'moveBlockTo': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            const end = findSubtreeEnd(blocks, idx);
            if (cmd.targetGap <= idx || cmd.targetGap > end + 1) {
              ctx.pushUndoSnapshot(page);
              const oldIndent = blocks[idx]!.indent;
              const delta = Math.max(0, cmd.targetDepth) - oldIndent;
              const subtree = blocks.slice(idx, end + 1).map((b) => ({
                ...b,
                indent: Math.max(0, b.indent + delta),
              }));
              blocks.splice(idx, subtree.length);
              const insertAt = cmd.targetGap > idx ? cmd.targetGap - subtree.length : cmd.targetGap;
              blocks.splice(Math.max(0, Math.min(blocks.length, insertAt)), 0, ...subtree);
              mutated = true;
            }
          }
          break;
        }
        case 'moveRange': {
          const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
          const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
          if (a >= 0 && b >= 0) {
            const first = Math.min(a, b);
            const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
            if (cmd.targetGap <= first || cmd.targetGap > lastEnd + 1) {
              ctx.pushUndoSnapshot(page);
              const oldIndent = blocks[first]!.indent;
              const delta = Math.max(0, cmd.targetDepth) - oldIndent;
              const slice = blocks.slice(first, lastEnd + 1).map((item) => ({
                ...item,
                indent: Math.max(0, item.indent + delta),
              }));
              blocks.splice(first, slice.length);
              const insertAt = cmd.targetGap > first ? cmd.targetGap - slice.length : cmd.targetGap;
              blocks.splice(Math.max(0, Math.min(blocks.length, insertAt)), 0, ...slice);
              mutated = true;
            }
          }
          break;
        }
        case 'removeRange': {
          const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
          const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
          if (a >= 0 && b >= 0) {
            const first = Math.min(a, b);
            const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
            ctx.pushUndoSnapshot(page);
            blocks.splice(first, lastEnd - first + 1);
            mutated = true;
          }
          break;
        }
        case 'indentRange': {
          const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
          const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
          if (a >= 0 && b >= 0) {
            const first = Math.min(a, b);
            const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
            if (first > 0) {
              ctx.pushUndoSnapshot(page);
              for (let i = first; i <= lastEnd; i += 1) {
                blocks[i] = { ...blocks[i]!, indent: Math.min(6, blocks[i]!.indent + 1) };
              }
              mutated = true;
            }
          }
          break;
        }
        case 'outdentRange': {
          const a = blocks.findIndex((b) => b.id === cmd.firstBlockId);
          const b = blocks.findIndex((bk) => bk.id === cmd.lastBlockId);
          if (a >= 0 && b >= 0) {
            const first = Math.min(a, b);
            const lastEnd = findSubtreeEnd(blocks, Math.max(a, b));
            ctx.pushUndoSnapshot(page);
            for (let i = first; i <= lastEnd; i += 1) {
              blocks[i] = { ...blocks[i]!, indent: Math.max(0, blocks[i]!.indent - 1) };
            }
            mutated = true;
          }
          break;
        }
        case 'setTaskStatus': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            ctx.pushUndoSnapshot(page);
            const st = cmd.status.toLowerCase();
            if (!st || st === 'none') {
              blocks[idx] = { ...blocks[idx]!, isTask: false, done: false, taskStatus: undefined };
            } else {
              blocks[idx] = {
                ...blocks[idx]!,
                isTask: true,
                done: st === 'done' || st === 'cancelled',
                taskStatus: st,
              };
            }
            mutated = true;
          }
          break;
        }
        case 'setBlockPriority': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            ctx.pushUndoSnapshot(page);
            const pr = cmd.priority.toLowerCase();
            blocks[idx] = {
              ...blocks[idx]!,
              priority: pr === 'a' || pr === 'b' || pr === 'c' ? pr : undefined,
            };
            mutated = true;
          }
          break;
        }
        case 'setBlockDate': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            ctx.pushUndoSnapshot(page);
            const cur = blocks[idx]!;
            const kind = cmd.kind.toLowerCase();
            const dateVal = cmd.date?.trim() || undefined;
            const timeVal = cmd.time?.trim() || undefined;
            const recVal = cmd.recurrence !== undefined ? (cmd.recurrence.trim() || undefined) : cur.recurrence;
            if (kind === 'due') {
              blocks[idx] = { ...cur, due: dateVal, dueIso: dateVal, recurrence: recVal };
            } else if (kind === 'scheduled') {
              blocks[idx] = { ...cur, scheduled: dateVal, scheduledIso: dateVal, recurrence: recVal };
            } else if (kind === 'start') {
              blocks[idx] = { ...cur, start: dateVal, startIso: dateVal, recurrence: recVal };
            } else if (kind === 'reminder') {
              blocks[idx] = {
                ...cur,
                reminder: dateVal ? (timeVal ? `${dateVal} ${timeVal}` : dateVal) : undefined,
                reminderIso: dateVal,
                reminderTime: timeVal,
                reminderAlarm: dateVal ? Boolean(cmd.alarm) : undefined,
                recurrence: recVal,
              };
            } else if (kind === 'recurrence') {
              blocks[idx] = { ...cur, recurrence: recVal };
            }
            mutated = true;
          }
          break;
        }
        case 'setBlockDependency': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx >= 0) {
            ctx.pushUndoSnapshot(page);
            let depId = cmd.dependencyId.trim();
            if (cmd.action === 'add' && !depId && cmd.targetBlockId) {
              const tIdx = blocks.findIndex((b) => b.id === cmd.targetBlockId);
              if (tIdx >= 0) {
                depId = blocks[tIdx]!.taskId || `t${Math.random().toString(36).slice(2, 6)}`;
                blocks[tIdx] = { ...blocks[tIdx]!, taskId: depId };
              }
            }
            const prevDeps = blocks[idx]!.dependsOn ?? [];
            const nextDeps =
              cmd.action === 'remove'
                ? prevDeps.filter((d) => d !== depId)
                : depId && !prevDeps.includes(depId)
                  ? [...prevDeps, depId]
                  : prevDeps;
            blocks[idx] = {
              ...blocks[idx]!,
              dependsOn: nextDeps.length > 0 ? nextDeps : undefined,
              blocked: nextDeps.length > 0 ? true : undefined,
            };
            mutated = true;
          }
          break;
        }
        case 'ensureBlockId': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx < 0) {
            throw new RpcCallError(`Block not found: ${cmd.blockId}`, 'not_found');
          }
          if (!blocks[idx]!.blockId) {
            ctx.pushUndoSnapshot(page);
            const newId = `b${idx + 1}x9k`;
            blocks[idx] = { ...blocks[idx]!, blockId: newId };
            mutated = true;
          }
          break;
        }
        case 'pasteMarkdown': {
          const idx = blocks.findIndex((b) => b.id === cmd.blockId);
          if (idx < 0) throw new Error(`Block not found: ${cmd.blockId}`);
          ctx.pushUndoSnapshot(page);
          pasteIntoBlock(idx, cmd.text, cmd.from, cmd.to, cmd.markdown, cmd.plain === true);
          mutated = true;
          break;
        }
        case 'toggleBlockFold': {
          blocks = blocks.map((b) =>
            b.id === cmd.blockId ? { ...b, collapsed: !b.collapsed } : b,
          );
          break;
        }
        case 'toggleBlockTask': {
          const target = blocks.find((b) => b.id === cmd.blockId);
          if (target) {
            ctx.pushUndoSnapshot(page);
            blocks = blocks.map((b) =>
              b.id === cmd.blockId
                ? b.isTask
                  ? { ...b, done: !b.done }
                  : { ...b, isTask: true, done: false }
                : b,
            );
            mutated = true;
          }
          break;
        }
        case 'setMode': {
          mode = cmd.mode;
          break;
        }
        case 'replaceSource': {
          ctx.pushUndoSnapshot(page);
          content = cmd.source;
          blocks = markdownToBlocks(page.id, content);
          mutated = true;
          break;
        }
      }

      blocks = recomputeBlockMeta(blocks);
      if (mutated && cmd.type !== 'replaceSource') {
        content = blocksToMarkdown(blocks);
      } else if (!isUndoable) {
        content = page.content;
      }
    }

    if (wasUnwritten && content === page.content && mode === page.mode) {
      // A day without a note stays one until something is written into it.
      return { pageId: page.id, mode, blocks, source: content };
    }
    if (wasUnwritten) ctx.notePeriodicWritten(page.id);
    ctx.pages.set(page.id, {
      ...page,
      mode,
      blocks,
      content,
      updatedAt: 'teraz',
    });
    ctx.emit({
      type: 'vault.changed',
      vaultPath: ctx.vaultPath,
      reason: page.folderId === 'folder-journals' ? 'journal' : 'pages',
    });
    return {
      pageId: page.id,
      mode,
      blocks,
      source: content,
      ...(draftKeptAs ? { draftKeptAs } : {}),
      ...(pasteFocus ? { focus: pasteFocus } : {}),
      changes: blockChanges(page.blocks, blocks),
    };
    },

    'editor.blockRefs': (params) => {
    const p = (params ?? {}) as RpcParams<'editor.blockRefs'>;
    const q = (p.query ?? '').trim().toLowerCase();
    const limit = p.limit ?? 24;
    const items: Array<{
      pageId: string;
      pageTitle: string;
      blockId: string;
      explicitId?: string;
      text: string;
      line: number;
    }> = [];
    for (const pg of ctx.pages.values()) {
      if (p.pageId && pg.id !== p.pageId) continue;
      pg.blocks.forEach((blk, idx) => {
        if (!blk.text.trim()) return;
        if (q && !blk.text.toLowerCase().includes(q) && !pg.title.toLowerCase().includes(q)) {
          return;
        }
        items.push({
          pageId: pg.id,
          pageTitle: pg.title,
          blockId: blk.id,
          explicitId: blk.blockId,
          text: blk.text.slice(0, 160),
          line: idx,
        });
      });
    }
    return { items: items.slice(0, limit) };
    },

    'editor.headings': (params) => {
    const p = (params ?? {}) as RpcParams<'editor.headings'>;
    const pf = (p.pageTitle ?? '').trim().toLowerCase();
    const q = (p.query ?? '').trim().toLowerCase();
    const items: Array<{
      pageId: string;
      pageTitle: string;
      heading: string;
      level: number;
      alias?: string;
    }> = [];
    for (const pg of ctx.pages.values()) {
      if (pf && !pg.title.toLowerCase().includes(pf)) continue;
      const aliasProp = pg.properties.find(
        (pr) => pr.key.toLowerCase() === 'aliases' || pr.key.toLowerCase() === 'alias',
      );
      for (const line of pg.content.split('\n')) {
        const hm = /^(#{1,6})\s+(.+)$/.exec(line.trim());
        if (!hm) continue;
        const heading = hm[2]!.trim();
        if (q && !heading.toLowerCase().includes(q)) continue;
        items.push({
          pageId: pg.id,
          pageTitle: pg.title,
          heading,
          level: hm[1]!.length,
          alias: aliasProp?.value,
        });
      }
    }
    return { items: items.slice(0, 40) };
    },

    'editor.pasteHtml': (params) => {
    // Mock only: a small DOMParser subset of Rust's `pasted_html_to_markdown` (paragraphs,
    // headings, lists, bold, italic, links to http(s)/mailto, absolute http(s) pictures) so
    // the editor's paste paths can be exercised without the shell. The real converter and its
    // sanitising are `brulion-io` (tested there).
    const p = params as RpcParams<'editor.pasteHtml'>;
    const text = p.text ?? '';
    const limit = 4 * 1024 * 1024;
    const bytes = (value: string) => new TextEncoder().encode(value).length;
    if (bytes(p.html) > limit || bytes(text) > limit) {
      return { outcome: 'tooLarge', droppedImages: 0 };
    }
    if (p.html.includes('<meta name="generator" content="Brulion">')) {
      return { outcome: 'ownCopy', droppedImages: 0 };
    }
    if (/(^|\n)[ \t]*([-*+] |\d{1,9}[.)] |#{1,6} |>|```)|\[\[|\]\(|\*\*|`/.test(text)) {
      return { outcome: 'textIsMarkdown', droppedImages: 0 };
    }
    let droppedImages = 0;
    const escape = (value: string) =>
      value.replace(/\s+/g, ' ').replace(/([\\`*_[\]])/g, '\\$1').replace(/<(?=[A-Za-z/!?])/g, '\\<');
    const inline = (node: Node): string => {
      if (node.nodeType === Node.TEXT_NODE) return escape(node.textContent ?? '');
      if (!(node instanceof Element)) return '';
      const inner = () => Array.from(node.childNodes).map(inline).join('');
      switch (node.tagName.toLowerCase()) {
        case 'script':
        case 'style':
          return '';
        case 'b':
        case 'strong':
          return `**${inner()}**`;
        case 'i':
        case 'em':
          return `*${inner()}*`;
        case 'br':
          return '\n';
        case 'a': {
          const href = (node.getAttribute('href') ?? '').trim();
          return /^(https?:\/\/[^\s]+|mailto:[^\s]+)$/i.test(href) ? `[${inner()}](${href})` : inner();
        }
        case 'img': {
          const src = (node.getAttribute('src') ?? '').trim();
          if (/^https?:\/\/[^\s]+$/i.test(src)) return `![${escape(node.getAttribute('alt') ?? '')}](${src})`;
          droppedImages += 1;
          return '';
        }
        default:
          return inner();
      }
    };
    const blocks: string[] = [];
    const walk = (node: Node, depth: number) => {
      if (!(node instanceof Element)) {
        const t = inline(node).trim();
        if (t) blocks.push(t);
        return;
      }
      const tag = node.tagName.toLowerCase();
      if (tag === 'ul' || tag === 'ol') {
        let n = 0;
        for (const li of Array.from(node.children)) {
          n += 1;
          const own = Array.from(li.childNodes)
            .filter((c) => !(c instanceof Element && /^(ul|ol)$/i.test(c.tagName)))
            .map(inline)
            .join('')
            .trim();
          blocks.push(`${'  '.repeat(depth)}${tag === 'ol' ? `${n}.` : '-'} ${own}`);
          for (const sub of Array.from(li.children)) {
            if (/^(ul|ol)$/i.test(sub.tagName)) walk(sub, depth + 1);
          }
        }
      } else if (/^h[1-6]$/.test(tag)) {
        blocks.push(`${'#'.repeat(Number(tag[1]))} ${inline(node).trim()}`);
      } else if (tag === 'p' || tag === 'div' || tag === 'li') {
        const hasBlocks = Array.from(node.children).some((c) =>
          /^(p|div|ul|ol|h[1-6])$/i.test(c.tagName),
        );
        if (hasBlocks) {
          for (const child of Array.from(node.childNodes)) walk(child, depth);
        } else {
          const t = inline(node).trim();
          if (t) blocks.push(t);
        }
      } else if (tag !== 'script' && tag !== 'style') {
        const t = inline(node).trim();
        if (t) blocks.push(t);
      }
    };
    const doc = new DOMParser().parseFromString(p.html, 'text/html');
    // Inline nodes side by side are one paragraph.
    let line = '';
    const endLine = () => {
      if (line.trim()) blocks.push(line.trim());
      line = '';
    };
    for (const child of Array.from(doc.body.childNodes)) {
      if (child instanceof Element && /^(p|div|ul|ol|li|h[1-6])$/i.test(child.tagName)) {
        endLine();
        walk(child, 0);
      } else {
        line += inline(child);
      }
    }
    endLine();
    const markdown = blocks.join('\n').trim();
    if (!markdown) return { outcome: 'empty', droppedImages };
    const words = (value: string) => value.replace(/\\([!-/:-@[-`{-~])/g, '$1').split(/\s+/).filter(Boolean).join(' ');
    if (words(markdown) === words(text)) {
      return { outcome: 'noStructure', droppedImages };
    }
    return { outcome: 'converted', markdown, droppedImages };
    },

    'editor.inputRule': (params) => {
    const p = params as RpcParams<'editor.inputRule'>;
    const before = p.text.slice(0, Math.min(p.cursor, p.text.length));
    const pairs: Array<[string, string]> = [
      ['<->', '↔'],
      ['->', '→'],
      ['<-', '←'],
      ['=>', '⇒'],
      ['!=', '≠'],
      ['<=', '≤'],
      ['>=', '≥'],
      ['...', '…'],
      ['--', '—'],
    ];
    const inCode = (before.match(/`/g)?.length ?? 0) % 2 === 1;
    if (!inCode) {
      for (const [pat, rep] of pairs) {
        if (before.endsWith(pat)) {
          return {
            matched: true,
            from: before.length - pat.length,
            to: before.length,
            replace: rep,
          };
        }
      }
    }
    return { matched: false, from: 0, to: 0, replace: '' };
    },

    'vim.feed': (params) => {
    const p = params as RpcParams<'vim.feed'>;
    if (p.mode) {
      ctx.mockVimMode = p.mode;
    }
    const lines = p.text.split('\n');
    let line = Math.max(0, Math.min(lines.length - 1, p.line));
    let col = Math.max(0, Math.min((lines[line] ?? '').length, p.column));
    let handled = true;

    if (ctx.mockVimMode === 'insert') {
      if (p.key === 'Escape' || p.key === 'Esc' || (p.ctrl && p.key === '[')) {
        ctx.mockVimMode = 'normal';
        ctx.mockVimPending = '';
        col = Math.max(0, col - 1);
      } else {
        handled = false;
      }
    } else {
      if (p.key === 'Escape' || p.key === 'Esc') {
        ctx.mockVimMode = 'normal';
        ctx.mockVimPending = '';
      } else if (p.key === 'i') {
        ctx.mockVimMode = 'insert';
        ctx.mockVimPending = '';
      } else if (p.key === 'a') {
        ctx.mockVimMode = 'insert';
        ctx.mockVimPending = '';
        col = Math.min((lines[line] ?? '').length, col + 1);
      } else if (p.key === 'v') {
        ctx.mockVimMode = ctx.mockVimMode === 'visual' ? 'normal' : 'visual';
        ctx.mockVimPending = '';
      } else if (p.key === 'h') {
        col = Math.max(0, col - 1);
        ctx.mockVimPending = '';
      } else if (p.key === 'l') {
        const curLine = lines[line] ?? '';
        col = Math.min(Math.max(0, curLine.length - 1), col + 1);
        ctx.mockVimPending = '';
      } else if (p.key === 'j') {
        line = Math.min(lines.length - 1, line + 1);
        col = Math.min(Math.max(0, (lines[line] ?? '').length - 1), col);
        ctx.mockVimPending = '';
      } else if (p.key === 'k') {
        line = Math.max(0, line - 1);
        col = Math.min(Math.max(0, (lines[line] ?? '').length - 1), col);
        ctx.mockVimPending = '';
      } else if (p.key === 'w') {
        const curLine = lines[line] ?? '';
        const rest = curLine.slice(col);
        const match = /^\S*\s+/.exec(rest);
        col = match ? Math.min(curLine.length, col + match[0].length) : curLine.length;
        ctx.mockVimPending = '';
      } else if (p.key === 'x') {
        const curLine = lines[line] ?? '';
        if (col < curLine.length) {
          lines[line] = curLine.slice(0, col) + curLine.slice(col + 1);
          col = Math.min(col, Math.max(0, lines[line]!.length - 1));
        }
        ctx.mockVimPending = '';
      } else if (p.key === 'd') {
        if (ctx.mockVimPending === 'd') {
          lines.splice(line, 1);
          if (lines.length === 0) lines.push('');
          line = Math.min(line, lines.length - 1);
          col = 0;
          ctx.mockVimPending = '';
        } else {
          ctx.mockVimPending = 'd';
        }
      } else if (p.key === '0') {
        col = 0;
        ctx.mockVimPending = '';
      } else if (p.key === '$') {
        col = Math.max(0, (lines[line] ?? '').length - 1);
        ctx.mockVimPending = '';
      } else {
        ctx.mockVimPending = '';
      }
    }

    const statusText =
      ctx.mockVimMode === 'insert'
        ? '-- INSERT --'
        : ctx.mockVimMode === 'visual'
          ? '-- VISUAL --'
          : ctx.mockVimPending
            ? `NORMAL (${ctx.mockVimPending})`
            : 'NORMAL';

    return {
      text: lines.join('\n'),
      line,
      column: col,
      mode: ctx.mockVimMode,
      statusText,
      commandBuffer: ctx.mockVimPending,
      handled,
    };
    },

    'vim.reset': (params) => {
    const p = (params ?? {}) as RpcParams<'vim.reset'>;
    ctx.mockVimMode = p.mode?.toLowerCase() === 'insert' ? 'insert' : 'normal';
    ctx.mockVimPending = '';
    return { mode: ctx.mockVimMode };
    },

    'table.mutate': (params) => {
    const p = params as RpcParams<'table.mutate'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const lines = page.content.split('\n');
    // Locate table blocks in Markdown
    const tables: Array<{ start: number; end: number }> = [];
    let li = 0;
    while (li < lines.length) {
      if (
        lines[li]!.trim().startsWith('|') &&
        li + 1 < lines.length &&
        /^\|[\s:-]+\|/.test(lines[li + 1]!.trim())
      ) {
        const start = li;
        li += 2;
        while (li < lines.length && lines[li]!.trim().startsWith('|')) li += 1;
        tables.push({ start, end: li });
      } else {
        li += 1;
      }
    }
    const span = tables[p.tableIndex];
    if (!span) {
      const richBlocks = computeMockRichBlocks(page, ctx.pages, ctx.settings.dark);
      return { page, richBlocks };
    }
    const parseRow = (line: string) =>
      line
        .trim()
        .replace(/^\|/, '')
        .replace(/\|$/, '')
        .split('|')
        .map((c) => c.trim());
    const header = parseRow(lines[span.start]!);
    const aligns = parseRow(lines[span.start + 1]!).map((sep) => {
      const s = sep.trim();
      if (s.startsWith(':') && s.endsWith(':')) return 'center';
      if (s.endsWith(':')) return 'right';
      return 'left';
    });
    const rows = lines.slice(span.start + 2, span.end).map(parseRow);
    const cols = Math.max(1, header.length, aligns.length);
    while (header.length < cols) header.push('');
    while (aligns.length < cols) aligns.push('left');
    for (const r of rows) {
      while (r.length < cols) r.push('');
    }
    const op = p.op;
    if (op.type === 'setCell') {
      // (Tables of the mock change by its own calls only: `op.base` is never out of date.)
      if (op.row < 0) header[op.col] = op.value;
      else if (rows[op.row]) rows[op.row]![op.col] = op.value;
    } else if (op.type === 'addRow') {
      rows.splice(op.at ?? rows.length, 0, Array(header.length).fill(''));
    } else if (op.type === 'deleteRow') {
      rows.splice(op.row, 1);
    } else if (op.type === 'moveRow') {
      const [moved] = rows.splice(op.from, 1);
      if (moved) rows.splice(op.to, 0, moved);
    } else if (op.type === 'addColumn') {
      const at = op.at ?? header.length;
      header.splice(at, 0, op.header || `Column ${header.length + 1}`);
      aligns.splice(at, 0, 'left');
      rows.forEach((r) => r.splice(at, 0, ''));
    } else if (op.type === 'deleteColumn' && header.length > 1) {
      header.splice(op.col, 1);
      aligns.splice(op.col, 1);
      rows.forEach((r) => r.splice(op.col, 1));
    } else if (op.type === 'moveColumn') {
      const [h] = header.splice(op.from, 1);
      const [a] = aligns.splice(op.from, 1);
      if (h !== undefined) header.splice(op.to, 0, h);
      if (a !== undefined) aligns.splice(op.to, 0, a);
      rows.forEach((r) => {
        const [c] = r.splice(op.from, 1);
        if (c !== undefined) r.splice(op.to, 0, c);
      });
    } else if (op.type === 'setAlignment') {
      aligns[op.col] = op.align === 'center' || op.align === 'right' ? op.align : 'left';
    } else if (op.type === 'sortByColumn') {
      rows.sort((a, b) => {
        const va = (a[op.col] ?? '').trim();
        const vb = (b[op.col] ?? '').trim();
        const na = Number(va);
        const nb = Number(vb);
        const cmp =
          !Number.isNaN(na) && !Number.isNaN(nb) && va !== '' && vb !== ''
            ? na - nb
            : va.localeCompare(vb);
        return op.ascending ? cmp : -cmp;
      });
    }
    const sepRow = aligns.map((a) => (a === 'center' ? ':---:' : a === 'right' ? '---:' : ':---'));
    const serialized = [
      `| ${header.join(' | ')} |`,
      `| ${sepRow.join(' | ')} |`,
      ...rows.map((r) => `| ${r.join(' | ')} |`),
    ];
    const nextLines = [...lines.slice(0, span.start), ...serialized, ...lines.slice(span.end)];
    const updatedPage: PageDetail = {
      ...page,
      content: nextLines.join('\n'),
      updatedAt: 'teraz',
    };
    ctx.pages.set(page.id, updatedPage);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    const richBlocks = computeMockRichBlocks(updatedPage, ctx.pages, ctx.settings.dark);
    return { page: updatedPage, richBlocks };
    },

    'table.exportCsv': (params) => {
    const p = params as RpcParams<'table.exportCsv'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const rich = computeMockRichBlocks(page, ctx.pages, ctx.settings.dark);
    const tbl = rich.tables[p.tableIndex];
    const sep = p.separator || ',';
    if (!tbl) return { csv: '', rows: 0, cols: 0 };
    const esc = (v: string) =>
      v.includes(sep) || v.includes('"') || v.includes('\n')
        ? `"${v.replace(/"/g, '""')}"`
        : v;
    const outLines = [
      tbl.headers.map(esc).join(sep),
      ...tbl.evaluatedCells.map((r) => r.map((c) => esc(c.value)).join(sep)),
    ];
    return {
      csv: `${outLines.join('\r\n')}\r\n`,
      rows: tbl.rows.length,
      cols: tbl.headers.length,
    };
    },
  };
}
