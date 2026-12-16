import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const notifySpy = vi.hoisted(() => vi.fn(async () => true));
vi.mock('./pwaRuntime', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./pwaRuntime')>();
  return { ...actual, sendWebNotification: notifySpy };
});

import {
  browserFireVaultEvent,
  browserListVaultRules,
  browserSaveVaultRule,
  browserTestFireVaultRule,
} from './browserParity';
import type { VaultAutomationRuleInput, VaultRuleActionKind } from './nativeBridge';

const KEY_RULES = 'brulion:browser-automation-rules';

class MemoryStorage {
  private map = new Map<string, string>();
  get length(): number {
    return this.map.size;
  }
  clear(): void {
    this.map.clear();
  }
  getItem(key: string): string | null {
    return this.map.has(key) ? this.map.get(key)! : null;
  }
  key(i: number): string | null {
    return Array.from(this.map.keys())[i] ?? null;
  }
  removeItem(key: string): void {
    this.map.delete(key);
  }
  setItem(key: string, value: string): void {
    this.map.set(key, String(value));
  }
}

function rule(overrides: Partial<VaultAutomationRuleInput> = {}): VaultAutomationRuleInput {
  return {
    name: 'Zażółć gęślą jaźń',
    enabled: true,
    trigger: 'note_edited',
    action: 'notify',
    actionPayload: 'Łódź woła',
    ...overrides,
  };
}

function stored(id: string) {
  const r = browserListVaultRules().rules.find((x) => x.id === id);
  if (!r) throw new Error(`rule ${id} not stored`);
  return r;
}

const UNSUPPORTED: string[] = [
  'append_daily',
  'append_to_page',
  'add_tag',
  'create_task',
  'run_ai_prompt',
  'run_extension_command',
  'teleport_note',
];

describe('browser vault automations', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', new MemoryStorage());
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-12-16T10:00:00Z'));
    notifySpy.mockClear();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  describe('browserTestFireVaultRule', () => {
    it('runs notify, sends the notification and records the run', async () => {
      const saved = browserSaveVaultRule(rule({ id: 'n1' }));
      expect(saved.runCount).toBe(0);
      const res = await browserTestFireVaultRule('n1');
      expect(res.ok).toBe(true);
      expect(res.action).toBe('notify');
      expect(notifySpy).toHaveBeenCalledTimes(1);
      expect(notifySpy).toHaveBeenCalledWith({
        title: 'Zażółć gęślą jaźń',
        body: 'Łódź woła',
      });
      const after = stored('n1');
      expect(after.runCount).toBe(1);
      expect(after.lastStatus).toBe('ok');
      expect(after.lastError).toBe('');
      expect(after.lastTriggeredAt).toBe('2026-12-16T10:00:00.000Z');
    });

    it.each(UNSUPPORTED)(
      'refuses %s: ok false, lastStatus error, runCount unchanged',
      async (action) => {
        browserSaveVaultRule(
          rule({
            id: `r-${action}`,
            action: action as VaultRuleActionKind,
            actionTarget: 'Dziennik.md',
          }),
        );
        const res = await browserTestFireVaultRule(`r-${action}`);
        expect(res.ok).toBe(false);
        expect(res.action).toBe(action);
        expect(res.summary).toContain(action);
        expect(res.summary).toMatch(/not supported in the browser/i);
        expect(res.summary).not.toMatch(/ran in browser/i);
        expect(notifySpy).not.toHaveBeenCalled();
        const after = stored(`r-${action}`);
        expect(after.runCount).toBe(0);
        expect(after.lastStatus).toBe('error');
        expect(after.lastError).toBe(res.summary);
        expect(after.lastTriggeredAt).toBe('');
      },
    );

    it('test-fire ignores the cooldown and runs every time', async () => {
      browserSaveVaultRule(rule({ id: 'cd', cooldownSeconds: 3600 }));
      await browserTestFireVaultRule('cd');
      const res = await browserTestFireVaultRule('cd');
      expect(res.ok).toBe(true);
      expect(stored('cd').runCount).toBe(2);
    });

    it('reports a missing rule without touching storage', async () => {
      const res = await browserTestFireVaultRule('brak-reguły');
      expect(res.ok).toBe(false);
      expect(res.summary).toBe('Rule not found');
      expect(browserListVaultRules().rules).toEqual([]);
    });

    it('a notify run after a failure clears the error', async () => {
      browserSaveVaultRule(rule({ id: 'x', action: 'add_tag' }));
      await browserTestFireVaultRule('x');
      expect(stored('x').lastStatus).toBe('error');
      browserSaveVaultRule(rule({ id: 'x', action: 'notify' }));
      expect((await browserTestFireVaultRule('x')).ok).toBe(true);
      expect(stored('x').lastStatus).toBe('ok');
      expect(stored('x').lastError).toBe('');
      expect(stored('x').runCount).toBe(1);
    });
  });

  describe('browserFireVaultEvent cooldown', () => {
    it('fires, is held back inside the cooldown, fires again once it elapses', async () => {
      browserSaveVaultRule(rule({ id: 'c', cooldownSeconds: 60 }));
      const ev = {
        trigger: 'note_edited' as const,
        pagePath: 'Notatki/Żółw.md',
      };

      expect(await browserFireVaultEvent(ev)).toHaveLength(1);
      expect(stored('c').runCount).toBe(1);

      vi.advanceTimersByTime(59_000);
      expect(await browserFireVaultEvent(ev)).toEqual([]);
      expect(stored('c').runCount).toBe(1);
      expect(notifySpy).toHaveBeenCalledTimes(1);

      vi.advanceTimersByTime(1_000);
      const again = await browserFireVaultEvent(ev);
      expect(again).toHaveLength(1);
      expect(again[0]!.ok).toBe(true);
      expect(stored('c').runCount).toBe(2);
      expect(stored('c').lastTriggeredAt).toBe('2026-12-16T10:01:00.000Z');
    });

    it('zero or unset cooldown fires every time', async () => {
      browserSaveVaultRule(rule({ id: 'z', cooldownSeconds: 0 }));
      browserSaveVaultRule(rule({ id: 'u' }));
      for (let i = 0; i < 3; i += 1) {
        expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toHaveLength(2);
      }
      expect(stored('z').runCount).toBe(3);
      expect(stored('u').runCount).toBe(3);
    });

    it('a corrupt lastTriggeredAt or a timestamp in the future does not block firing', async () => {
      browserSaveVaultRule(rule({ id: 'bad', cooldownSeconds: 600 }));
      browserSaveVaultRule(rule({ id: 'future', cooldownSeconds: 600 }));
      const all = browserListVaultRules().rules.map((r) =>
        r.id === 'bad'
          ? { ...r, lastTriggeredAt: 'wczoraj o świcie' }
          : { ...r, lastTriggeredAt: '2027-01-01T00:00:00Z' },
      );
      localStorage.setItem(KEY_RULES, JSON.stringify(all));
      const res = await browserFireVaultEvent({ trigger: 'note_edited' });
      expect(res.map((r) => r.ruleId).sort()).toEqual(['bad', 'future']);
    });

    it('a failed (unsupported) run does not start the cooldown', async () => {
      browserSaveVaultRule(rule({ id: 'f', action: 'append_daily', cooldownSeconds: 600 }));
      const first = await browserFireVaultEvent({ trigger: 'note_edited' });
      expect(first).toHaveLength(1);
      expect(first[0]!.ok).toBe(false);
      const second = await browserFireVaultEvent({ trigger: 'note_edited' });
      expect(second).toHaveLength(1);
      expect(stored('f').runCount).toBe(0);
      expect(stored('f').lastStatus).toBe('error');
    });
  });

  describe('browserFireVaultEvent filters', () => {
    it('matches folder, tag and contains filters with Polish diacritics', async () => {
      browserSaveVaultRule(rule({ id: 'folder', filterFolder: 'Notatki/Żółw' }));
      browserSaveVaultRule(rule({ id: 'tag', filterTag: 'GĘŚLĄ' }));
      browserSaveVaultRule(rule({ id: 'contains', filterContains: 'zażółć GĘŚLĄ' }));

      const hit = await browserFireVaultEvent({
        trigger: 'note_edited',
        pagePath: 'Notatki/Żółw/ąćęłńóśźż.md',
        tag: 'gęślą',
        text: 'Pierwsze zdanie: Zażółć gęślą jaźń.',
      });
      expect(hit.map((r) => r.ruleId).sort()).toEqual(['contains', 'folder', 'tag']);

      const miss = await browserFireVaultEvent({
        trigger: 'note_edited',
        pagePath: 'Notatki/Zolw/x.md',
        tag: 'gesla',
        text: 'Zazolc gesla jazn',
      });
      expect(miss).toEqual([]);
    });

    it('skips disabled rules, other triggers and an empty rule list', async () => {
      expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toEqual([]);
      browserSaveVaultRule(rule({ id: 'off', enabled: false }));
      browserSaveVaultRule(rule({ id: 'other', trigger: 'note_created' }));
      expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toEqual([]);
      expect(stored('off').runCount).toBe(0);
    });

    it('treats whitespace-only filters as no filter', async () => {
      browserSaveVaultRule(
        rule({
          id: 'ws',
          filterFolder: '   ',
          filterTag: ' ',
          filterContains: '\t',
        }),
      );
      expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toHaveLength(1);
    });

    it('survives corrupt localStorage', async () => {
      localStorage.setItem(KEY_RULES, '{nie json');
      expect(browserListVaultRules().rules).toEqual([]);
      expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toEqual([]);
      const saved = browserSaveVaultRule(rule({ id: 'fresh' }));
      expect(saved.runCount).toBe(0);
      expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toHaveLength(1);
    });

    it('reads valid JSON that is not a rule list as no rules', async () => {
      for (const raw of ['{"id":"x"}', '42', '[null, 7, {"name":"bez id"}]']) {
        localStorage.setItem(KEY_RULES, raw);
        expect(browserListVaultRules().rules).toEqual([]);
        expect(await browserFireVaultEvent({ trigger: 'note_edited' })).toEqual([]);
        expect((await browserTestFireVaultRule('x')).summary).toBe('Rule not found');
      }
      const saved = browserSaveVaultRule(rule({ id: 'after' }));
      expect(browserListVaultRules().rules).toEqual([saved]);
    });
  });
});
