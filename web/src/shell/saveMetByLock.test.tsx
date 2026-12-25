import { cleanup } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcCallError, type RpcMethodName } from '@/rpc';
import {
  NOTE,
  PASSWORD,
  openNote,
  pageText,
  PLAIN_PAGE,
  run,
  startTimedShell,
  state,
  type TimedShell,
  unlockNote,
} from '@/test/timedShell';
import { useAppStore } from '@/store/appStore';

let shell: TimedShell;

beforeEach(async () => {
  vi.useFakeTimers({ now: new Date('2026-12-23T10:00:00') });
  shell = await startTimedShell();
});

afterEach(() => {
  cleanup();
  state().dispose();
  vi.useRealTimers();
});

const REFUSED: RpcMethodName[] = [
  'page.read',
  'page.outline',
  'page.backlinks',
  'page.richBlocks',
  'stats.summary',
  'encryption.status',
];
const lockApp = () => {
  const refuse = () => {
    throw new RpcCallError('The app is locked', 'locked');
  };
  for (const method of REFUSED) shell.answers.set(method, refuse);
  const locked = { ...state().lockStatus, pinConfigured: true, locked: true, keyringCount: 0 };
  shell.answers.set('lock.status', () => locked);
  shell.emit({ type: 'lock.changed', locked: true });
};

it.each([
  ['the app locks before the answer', 'page.write', lockApp],
  ['the notes lock by hand before the answer', 'page.write', () => shell.lock()],
  ['the notes lock by hand after the answer', 'page.outline', () => shell.lock()],
] as const)('a save brings no text back when %s', async (_, held, lock) => {
  await openNote();
  const page = state().activePage!;
  const card = { id: NOTE, title: page.title, content: page.content, tags: [], encrypted: true };
  useAppStore.setState({ splitPage: page, splitPageId: NOTE, stackedPages: [card] as never });
  shell.hold(held);
  let saved!: Promise<void>;
  await run(() => {
    saved = state().savePageContent(NOTE, `${page.content}\nTajna gęś`);
  });
  await run(async () => void (await lock()));
  await run(() => shell.release(held));
  // (It is written: whoever hears of a failure writes it again.)
  await run(() => saved);
  expect(state().activePage).toMatchObject({ id: NOTE, unlocked: false, content: '', blocks: [] });
  expect(state().splitPage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
  expect(state().stackedPages[0]).toMatchObject({ id: NOTE, content: '' });
  expect(pageText()).not.toContain('Tajna gęś');
});

const locks = [
  ['the app', lockApp],
  ['the notes, by hand,', () => shell.lock()],
] as const;

it.each(locks)('opening a note brings no text when %s lock before the answer', async (_, lock) => {
  await openNote();
  await run(() => state().openPage(PLAIN_PAGE));
  shell.hold('page.read');
  void state().openPage(NOTE);
  void state().openInSplitPane(NOTE);
  // (A refresh reads the page that is on its way, too.)
  void state().refreshCoreData().catch(() => {});
  await run(() => {});
  expect(state().activePageId).toBe(NOTE);
  await run(async () => void (await lock()));
  await run(() => shell.release('page.read'));
  expect(state().activePage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
  expect(state().splitPage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
  expect(state().activePageOutline).toEqual([]);
  expect(state().activePageEncryption?.isUnlocked).not.toBe(true);
});

/** The next `page.read` of the note is answered with its open text, but not before the end. */
async function readBeforeLock() {
  const open = state().activePage!;
  expect(open).toMatchObject({ id: NOTE, unlocked: true });
  const plain = { ...open, id: PLAIN_PAGE, encrypted: false, unlocked: undefined };
  let answer!: () => void;
  const waits = new Promise<void>((resolve) => (answer = resolve));
  shell.answers.set('page.read', async (params) => {
    if ((params as { pageId: string }).pageId !== NOTE) return plain;
    shell.answers.delete('page.read');
    await waits;
    return open;
  });
  return () => run(answer);
}

it('a lock leaves no text in the sidebar stack that was asked for before it', async () => {
  await openNote();
  const answer = await readBeforeLock();
  await run(() => void state().pushToSidebarStack(NOTE));
  await run(() => shell.lock());
  await answer();
  expect(state().stackedPages[0]).toMatchObject({ id: NOTE, content: '' });
});

it('a note that locks again while the rest of its unlock is read stays locked', async () => {
  await openNote();
  await run(() => shell.lock());
  shell.hold('page.outline');
  await run(() => void state().unlockEncryptedNote(NOTE, PASSWORD));
  await run(() => shell.lock());
  await run(() => shell.release('page.outline'));
  expect(state().activePage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
});

it('what one lock reads again brings no text back after an unlock and another lock', async () => {
  await openNote();
  const answer = await readBeforeLock();
  await run(() => shell.lock());
  await unlockNote();
  await run(() => shell.lock());
  await answer();
  expect(state().activePage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
});

it('a refresh brings no text into the split pane that locked meanwhile', async () => {
  await openNote();
  await run(() => state().openInSplitPane(NOTE));
  const answer = await readBeforeLock();
  useAppStore.setState({ activePageId: PLAIN_PAGE, activePage: null });
  await run(() => void state().refreshCoreData().catch(() => {}));
  await run(() => shell.lock());
  await answer();
  expect(state().splitPage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
});

it('the lock of another note, or one before an unlock, takes no text away', async () => {
  await openNote();
  const page = state().activePage!;
  const card = { id: NOTE, title: page.title, content: '', tags: [], encrypted: true };
  useAppStore.setState({ stackedPages: [card] as never });
  const save = async (added: string, meanwhile: () => unknown) => {
    const text = `${page.content}\n${added}`;
    shell.hold('page.write');
    let saved!: Promise<void>;
    await run(() => {
      saved = state().savePageContent(NOTE, text);
    });
    await run(async () => void (await meanwhile()));
    await run(() => shell.release('page.write'));
    await run(() => saved);
    expect(state().activePage).toMatchObject({ id: NOTE, unlocked: true, content: text });
    expect(state().stackedPages[0]).toMatchObject({ id: NOTE, content: text });
  };
  await save('Nowa gęś', () =>
    shell.emit({ type: 'encryption.locked', pageId: 'Inna.mdenc', byHand: true }),
  );
  await save('Druga gęś', async () => {
    await shell.lock();
    await unlockNote();
  });
});

it('the lock of another note leaves the text of the one that is opened', async () => {
  await openNote();
  await run(() => state().openPage(PLAIN_PAGE));
  shell.hold('page.read');
  void state().openPage(NOTE);
  await run(() => {});
  await run(() => shell.emit({ type: 'encryption.locked', pageId: 'Inna.mdenc', byHand: true }));
  await run(() => shell.release('page.read'));
  expect(state().activePage).toMatchObject({ id: NOTE, unlocked: true });
  expect(state().activePageEncryption?.isUnlocked).toBe(true);
});

it.each(locks)('another language brings no text when %s lock before the answer', async (_, lock) => {
  await openNote();
  shell.hold('page.read');
  const before = shell.calls.length;
  void state().updateSettings({ language: state().language === 'de' ? 'en' : 'de' });
  await run(() => {});
  expect(shell.calls.slice(before).map(({ method }) => method)).toContain('page.read');
  await run(async () => void (await lock()));
  await run(() => shell.release('page.read'));
  expect(state().activePageId).toBe(NOTE);
  expect(state().activePage).toMatchObject({ id: NOTE, unlocked: false, content: '' });
  expect(state().activePageEncryption?.isUnlocked).not.toBe(true);
});
