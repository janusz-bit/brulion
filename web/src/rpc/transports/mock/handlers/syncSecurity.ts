import type {
  BackupEntry,
  CleanupItemDto,
  InlineEncryptedSpanDto,
  PageDetail,
  RpcParams,
} from '../../../protocol';
import { MOCK_RETRY_DELAYS_MS } from '../theme';
import { recomputeBlockMeta, markdownToBlocks, computeMockLineDiff } from '../blocks';
import type { MockContext, MockHandlerMap } from '../types';

export type SyncSecurityMethod =
  | 'sync.status'
  | 'sync.trigger'
  | 'conflicts.list'
  | 'conflicts.resolve'
  | 'lock.status'
  | 'lock.lock'
  | 'lock.unlock'
  | 'lock.configure'
  | 'lock.activity'
  | 'encryption.status'
  | 'encryption.unlockNote'
  | 'encryption.lockNote'
  | 'encryption.encryptNote'
  | 'encryption.decryptNotePermanently'
  | 'encryption.encryptInline'
  | 'encryption.decryptInline'
  | 'backups.list'
  | 'backups.create'
  | 'backups.saveConfig'
  | 'backups.delete'
  | 'backups.runScheduled'
  | 'backups.restoreFromFile'
  | 'backups.restore'
  | 'trash.list'
  | 'trash.restore'
  | 'trash.deletePermanent'
  | 'trash.empty'
  | 'history.list'
  | 'history.read'
  | 'history.restore'
  | 'cleanup.scan'
  | 'cleanup.trash'
  | 'notifications.list'
  | 'notifications.markAllRead'
  | 'reminders.snooze'
  | 'reminders.dismissMissed';

export function createSyncSecurityHandlers(ctx: MockContext): Pick<MockHandlerMap, SyncSecurityMethod> {
  return {
    'sync.status': () => {
    return { ...ctx.syncStatus };
    },

    'sync.trigger': () => {
    ctx.syncStatus = {
      ...ctx.syncStatus,
      state: 'synced',
      lastSyncedAt: 'teraz',
      conflictCount: 0,
    };
    ctx.emit({ type: 'sync.status', status: { ...ctx.syncStatus } });
    ctx.emit({
      type: 'toast',
      id: ctx.nextId('toast'),
      message:
        ctx.settings.language === 'en'
          ? 'Synchronization complete'
          : ctx.settings.language === 'de'
            ? 'Synchronisierung abgeschlossen'
            : 'Synchronizacja zakończona',
      tone: 'success',
    });
    return { ...ctx.syncStatus };
    },

    'conflicts.list': () => {
    return {
      conflicts: ctx.conflicts.map((c) => ({ ...c })),
    };
    },

    'conflicts.resolve': (params) => {
    const p = params as RpcParams<'conflicts.resolve'>;
    const exists = ctx.conflicts.some((c) => c.id === p.conflictId);
    if (!exists) {
      return { resolved: false, remaining: ctx.conflicts.length };
    }
    ctx.conflicts = ctx.conflicts.filter((c) => c.id !== p.conflictId);
    if (ctx.syncStatus.state === 'conflict' || ctx.syncStatus.conflictCount > 0) {
      ctx.syncStatus = {
        ...ctx.syncStatus,
        conflictCount: ctx.conflicts.length,
        state: ctx.conflicts.length > 0 ? 'conflict' : 'synced',
      };
      ctx.emit({ type: 'sync.status', status: { ...ctx.syncStatus } });
    }
    const choiceLabel =
      p.choice === 'local'
        ? ctx.settings.language === 'en'
          ? 'Kept local version'
          : ctx.settings.language === 'de'
            ? 'Lokale Version behalten'
            : 'Zachowano wersję lokalną'
        : p.choice === 'remote'
          ? ctx.settings.language === 'en'
            ? 'Kept remote version'
            : ctx.settings.language === 'de'
              ? 'Entfernte Version behalten'
              : 'Zachowano wersję zdalną'
          : p.choice === 'merged'
            ? ctx.settings.language === 'en'
              ? 'Saved merged conflict resolution'
              : ctx.settings.language === 'de'
                ? 'Zusammengeführte Konfliktlösung gespeichert'
                : 'Zapisano scalony plik'
            : ctx.settings.language === 'en'
              ? 'Kept both versions'
              : ctx.settings.language === 'de'
                ? 'Beide Versionen behalten'
                : 'Zachowano obie wersje';
    ctx.emit({
      type: 'toast',
      id: ctx.nextId('toast'),
      message: choiceLabel,
      tone: 'success',
    });
    return { resolved: true, remaining: ctx.conflicts.length };
    },

    'lock.status': () => {
    return ctx.buildLockStatus();
    },

    'lock.lock': () => {
    ctx.replaceUndo = null;
    ctx.setLocked(true);
    return { locked: true };
    },

    'lock.unlock': (params) => {
    const p = params as RpcParams<'lock.unlock'>;
    const now = Date.now();
    if (ctx.mockPassphrase === null) {
      ctx.setLocked(false);
      ctx.failedAttempts = 0;
      ctx.retryUntilMs = 0;
      ctx.lastActivityMs = now;
      return { unlocked: true, retryAfterMs: 0, failedAttempts: 0 };
    }
    if (ctx.retryUntilMs > now) {
      const waitMs = ctx.retryUntilMs - now;
      const secs = Math.ceil(waitMs / 1000);
      const msg =
        ctx.settings.language === 'en'
          ? `Too many failed attempts. Wait ${secs} s before trying again.`
          : ctx.settings.language === 'de'
            ? `Zu viele Fehlversuche. Bitte ${secs} s bis zum nächsten Versuch warten.`
            : `Zbyt wiele prób. Odczekaj ${secs} s przed kolejną próbą.`;
      return {
        unlocked: false,
        error: msg,
        message: msg,
        retryAfterMs: waitMs,
        failedAttempts: ctx.failedAttempts,
      };
    }
    if (p.biometricVerified && ctx.settings.biometricUnlock) {
      ctx.setLocked(false);
      ctx.failedAttempts = 0;
      ctx.retryUntilMs = 0;
      ctx.lastActivityMs = now;
      return { unlocked: true, retryAfterMs: 0, failedAttempts: 0 };
    }
    const candidate = (p.passphrase ?? '').trim();
    if (candidate === ctx.mockPassphrase) {
      ctx.setLocked(false);
      ctx.failedAttempts = 0;
      ctx.retryUntilMs = 0;
      ctx.lastActivityMs = now;
      return { unlocked: true, retryAfterMs: 0, failedAttempts: 0 };
    }
    ctx.failedAttempts += 1;
    const delayIdx = ctx.failedAttempts - 5;
    const waitMs =
      delayIdx >= 0
        ? (MOCK_RETRY_DELAYS_MS[Math.min(delayIdx, MOCK_RETRY_DELAYS_MS.length - 1)] ?? 30_000)
        : 0;
    ctx.retryUntilMs = waitMs > 0 ? now + waitMs : 0;
    const error =
      waitMs > 0
        ? ctx.settings.language === 'en'
          ? `Too many failed attempts. Wait ${Math.ceil(waitMs / 1000)} s before trying again.`
          : ctx.settings.language === 'de'
            ? `Zu viele Fehlversuche. Bitte ${Math.ceil(waitMs / 1000)} s bis zum nächsten Versuch warten.`
            : `Zbyt wiele prób. Odczekaj ${Math.ceil(waitMs / 1000)} s przed kolejną próbą.`
        : ctx.settings.language === 'en'
          ? 'Incorrect passphrase. Try again.'
          : ctx.settings.language === 'de'
            ? 'Falsches Passwort. Bitte erneut versuchen.'
            : 'Nieprawidłowe hasło. Spróbuj ponownie.';
    return {
      unlocked: false,
      error,
      message: error,
      retryAfterMs: waitMs,
      failedAttempts: ctx.failedAttempts,
    };
    },

    'lock.configure': (params) => {
    const p = params as RpcParams<'lock.configure'>;
    if (ctx.isLocked) {
      throw new Error('Unlock Brulion before modifying App Lock settings');
    }
    const wantsRemove = Boolean(p.removePin);
    const newSecret = p.newPassphrase?.trim() ? p.newPassphrase : undefined;
    if ((wantsRemove || newSecret) && ctx.mockPassphrase !== null) {
      if ((p.currentPassphrase ?? '') !== ctx.mockPassphrase) {
        throw new Error(
          ctx.settings.language === 'en'
            ? 'Incorrect current PIN or passphrase.'
            : ctx.settings.language === 'de'
              ? 'Aktuelle PIN oder Passwort ist falsch.'
              : 'Nieprawidłowy obecny PIN lub hasło.',
        );
      }
    }
    if (p.idleTimeoutMinutes !== undefined) {
      ctx.autoLockMinutes = Math.max(0, Math.min(24 * 60, Math.floor(p.idleTimeoutMinutes)));
    }
    if (p.lockOnBackground !== undefined) {
      ctx.lockOnBackground = Boolean(p.lockOnBackground);
    }
    if (p.hint !== undefined) {
      ctx.lockHint = p.hint.trim() || undefined;
    }
    if (wantsRemove) {
      ctx.mockPassphrase = null;
      ctx.lockEnabled = false;
      ctx.lockHint = undefined;
      ctx.failedAttempts = 0;
      ctx.retryUntilMs = 0;
    } else if (newSecret) {
      if (newSecret.length < 4) {
        throw new Error('PIN or passphrase must be at least 4 characters.');
      }
      ctx.mockPassphrase = newSecret;
      ctx.lockEnabled = true;
      ctx.failedAttempts = 0;
      ctx.retryUntilMs = 0;
      ctx.lastActivityMs = Date.now();
    }
    return ctx.buildLockStatus();
    },

    'lock.activity': (params) => {
    const p = params as RpcParams<'lock.activity'>;
    const now = Date.now();
    if (p.event === 'activity') {
      ctx.lastActivityMs = now;
    } else if (p.event === 'background') {
      if (ctx.mockPassphrase !== null && ctx.lockOnBackground) {
        ctx.inBackground = true;
      }
    } else if (p.event === 'foreground') {
      if (ctx.inBackground && ctx.mockPassphrase !== null && ctx.lockOnBackground) {
        ctx.inBackground = false;
        ctx.setLocked(true);
      } else {
        ctx.inBackground = false;
        ctx.lastActivityMs = now;
      }
    } else if (p.event === 'tick') {
      if (
        ctx.mockPassphrase !== null &&
        !ctx.isLocked &&
        ctx.autoLockMinutes > 0 &&
        now - ctx.lastActivityMs >= ctx.autoLockMinutes * 60_000
      ) {
        ctx.setLocked(true);
      }
    }
    return ctx.buildLockStatus();
    },

    'encryption.status': (params) => {
    const p = params as RpcParams<'encryption.status'>;
    const page = ctx.getPageOrUnwrittenDay(p.pageId);
    const enc = ctx.encryptedNotes.get(page.id);
    const isUnlocked = enc ? ctx.unlockedNotes.has(page.id) : false;
    const readableText = enc ? (isUnlocked ? enc.plaintext : '') : page.content;
    const spans = readableText ? ctx.findMockInlineSpans(readableText) : [];
    const inlineSpans: InlineEncryptedSpanDto[] = spans.map((span) => {
      const cacheKey = `${page.id}::${span.payload}`;
      let decryptedText = ctx.revealedFragments.get(cacheKey);
      if (decryptedText === undefined) {
        const secret = ctx.inlineSecrets.get(span.payload);
        const remembered = ctx.sessionKeyring.get(page.id);
        if (secret && remembered && secret.password === remembered) {
          decryptedText = secret.plaintext;
          ctx.revealedFragments.set(cacheKey, decryptedText);
        }
      }
      return {
        index: span.index,
        start: span.start,
        end: span.end,
        hint: span.hint,
        version: 'v3',
        hidden: span.hidden,
        ...(decryptedText !== undefined ? { decryptedText } : {}),
      };
    });
    return {
      pageId: page.id,
      path: page.id,
      isEncryptedNote: Boolean(enc),
      isUnlocked,
      hint: enc?.hint ?? '',
      inlineSpans,
      keyringCount: ctx.sessionKeyring.size,
    };
    },

    'encryption.unlockNote': (params) => {
    const p = params as RpcParams<'encryption.unlockNote'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const enc = ctx.encryptedNotes.get(page.id);
    if (!enc) {
      throw new Error(`Page is not an encrypted .mdenc note: ${p.pageId}`);
    }
    if (p.password !== enc.password) {
      const error =
        ctx.settings.language === 'en'
          ? 'Wrong password (or the encrypted text was changed).'
          : ctx.settings.language === 'de'
            ? 'Falsches Passwort (oder der verschlüsselte Text wurde geändert).'
            : 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';
      return {
        ok: false,
        error,
        keyringCount: ctx.sessionKeyring.size,
      };
    }
    ctx.unlockedNotes.add(page.id);
    ctx.sessionKeyring.set(page.id, p.password);
    const detail: PageDetail = {
      ...page,
      content: enc.plaintext,
      blocks: recomputeBlockMeta(markdownToBlocks(page.id, enc.plaintext)),
      encrypted: true,
      unlocked: true,
      ...(enc.hint ? { encryptionHint: enc.hint } : {}),
    };
    ctx.pages.set(page.id, detail);
    return {
      ok: true,
      page: { ...detail },
      keyringCount: ctx.sessionKeyring.size,
    };
    },

    'encryption.lockNote': (params) => {
    const p = params as RpcParams<'encryption.lockNote'>;
    const target = p.pageId?.trim();
    if (target) {
      ctx.unlockedNotes.delete(target);
      ctx.sessionKeyring.delete(target);
      for (const key of Array.from(ctx.revealedFragments.keys())) {
        if (key.startsWith(`${target}::`)) {
          ctx.revealedFragments.delete(key);
        }
      }
    } else {
      ctx.lockEveryNote(true);
    }
    if (target) ctx.emit({ type: 'encryption.locked', pageId: target, byHand: true });
    return { ok: true, keyringCount: ctx.sessionKeyring.size };
    },

    'encryption.encryptNote': (params) => {
    const p = params as RpcParams<'encryption.encryptNote'>;
    const page = ctx.getPageOrThrow(p.pageId);
    if (!p.password) {
      throw new Error('Encryption password cannot be empty');
    }
    if (ctx.encryptedNotes.has(page.id)) {
      throw new Error(`Note is already encrypted: ${page.id}`);
    }
    const hint = p.hint?.trim() ?? '';
    const baseId = page.id.replace(/\.md$/i, '');
    const targetId = `${baseId}.mdenc`;
    ctx.encryptedNotes.set(targetId, {
      password: p.password,
      hint,
      plaintext: page.content,
    });
    ctx.unlockedNotes.add(targetId);
    ctx.sessionKeyring.set(targetId, p.password);
    ctx.encryptedVault = true;
    ctx.pages.delete(page.id);
    const detail: PageDetail = {
      ...page,
      id: targetId,
      updatedAt: 'teraz',
      encrypted: true,
      unlocked: true,
      ...(hint ? { encryptionHint: hint } : {}),
    };
    ctx.pages.set(targetId, detail);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      ok: true,
      pageId: targetId,
      path: targetId,
      page: { ...detail },
    };
    },

    'encryption.decryptNotePermanently': (params) => {
    const p = params as RpcParams<'encryption.decryptNotePermanently'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const enc = ctx.encryptedNotes.get(page.id);
    if (!enc) {
      throw new Error(`Note is not an encrypted .mdenc note: ${p.pageId}`);
    }
    if (p.password !== enc.password) {
      const error =
        ctx.settings.language === 'en'
          ? 'Wrong password (or the encrypted text was changed).'
          : ctx.settings.language === 'de'
            ? 'Falsches Passwort (oder der verschlüsselte Text wurde geändert).'
            : 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';
      return {
        ok: false,
        pageId: page.id,
        path: page.id,
        error,
      };
    }
    const targetId = page.id.replace(/\.(mdenc|encrypted)$/i, '') || `${page.id}-plain`;
    const plainBlocks = recomputeBlockMeta(markdownToBlocks(targetId, enc.plaintext));
    const restored: PageDetail = {
      ...page,
      id: targetId,
      content: enc.plaintext,
      blocks: plainBlocks,
      updatedAt: 'teraz',
      encrypted: undefined,
      unlocked: undefined,
      encryptionHint: undefined,
    };
    ctx.encryptedNotes.delete(page.id);
    ctx.unlockedNotes.delete(page.id);
    ctx.sessionKeyring.delete(page.id);
    ctx.pages.delete(page.id);
    ctx.pages.set(targetId, restored);
    ctx.emit({ type: 'encryption.decrypted', pageId: page.id });
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      ok: true,
      pageId: targetId,
      path: targetId,
      page: { ...restored },
    };
    },

    'encryption.encryptInline': (params) => {
    const p = params as RpcParams<'encryption.encryptInline'>;
    const page = ctx.getPageOrThrow(p.pageId);
    if (!p.text) {
      throw new Error('Text to encrypt cannot be empty');
    }
    if (!p.password) {
      throw new Error('Encryption password cannot be empty');
    }
    const enc = ctx.encryptedNotes.get(page.id);
    if (enc && !ctx.unlockedNotes.has(page.id)) {
      throw new Error('Encrypted note must be unlocked before editing');
    }
    const currentContent = enc ? enc.plaintext : page.content;
    const hint = p.hint?.trim() ?? '';
    const hidden = p.hidden ?? true;
    const payload = ctx.makeMockPayload();
    ctx.inlineSecrets.set(payload, {
      password: p.password,
      plaintext: p.text,
      hint,
      hidden,
    });
    const fragment = ctx.buildInlineFragment(payload, hint, hidden);
    let updatedContent: string;
    if (p.start !== undefined && p.end !== undefined && p.start <= p.end) {
      updatedContent =
        currentContent.slice(0, p.start) + fragment + currentContent.slice(p.end);
    } else if (!currentContent) {
      updatedContent = `${fragment}\n`;
    } else if (currentContent.endsWith('\n')) {
      updatedContent = `${currentContent}${fragment}\n`;
    } else {
      updatedContent = `${currentContent}\n${fragment}\n`;
    }
    if (enc) {
      enc.plaintext = updatedContent;
    }
    const updatedPage: PageDetail = {
      ...page,
      content: updatedContent,
      blocks: recomputeBlockMeta(markdownToBlocks(page.id, updatedContent)),
      updatedAt: 'teraz',
    };
    ctx.pages.set(page.id, updatedPage);
    ctx.sessionKeyring.set(page.id, p.password);
    ctx.revealedFragments.set(`${page.id}::${payload}`, p.text);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      ok: true,
      fragment,
      page: { ...updatedPage },
    };
    },

    'encryption.decryptInline': (params) => {
    const p = params as RpcParams<'encryption.decryptInline'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const enc = ctx.encryptedNotes.get(page.id);
    if (enc && !ctx.unlockedNotes.has(page.id)) {
      throw new Error('Encrypted note must be unlocked before decrypting passages');
    }
    const currentContent = enc ? enc.plaintext : page.content;
    const spans = ctx.findMockInlineSpans(currentContent);
    const span = spans[p.spanIndex];
    if (!span) {
      throw new Error(`Encrypted fragment ${p.spanIndex} not found in '${p.pageId}'`);
    }
    const secret = ctx.inlineSecrets.get(span.payload);
    const candidatePw = p.password?.length ? p.password : ctx.sessionKeyring.get(page.id);
    if (!candidatePw) {
      const error =
        ctx.settings.language === 'en'
          ? 'Enter a password to decrypt this passage.'
          : ctx.settings.language === 'de'
            ? 'Gib ein Passwort ein, um diesen Abschnitt zu entschlüsseln.'
            : 'Podaj hasło, aby odszyfrować ten fragment.';
      return { ok: false, error };
    }
    if (!secret || secret.password !== candidatePw) {
      const error =
        ctx.settings.language === 'en'
          ? 'Wrong password (or the encrypted text was changed).'
          : ctx.settings.language === 'de'
            ? 'Falsches Passwort (oder der verschlüsselte Text wurde geändert).'
            : 'Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona).';
      return { ok: false, error };
    }
    ctx.sessionKeyring.set(page.id, candidatePw);
    if (p.permanent) {
      const updatedContent =
        currentContent.slice(0, span.start) +
        secret.plaintext +
        currentContent.slice(span.end);
      if (enc) {
        enc.plaintext = updatedContent;
      }
      const updatedPage: PageDetail = {
        ...page,
        content: updatedContent,
        blocks: recomputeBlockMeta(markdownToBlocks(page.id, updatedContent)),
        updatedAt: 'teraz',
      };
      ctx.pages.set(page.id, updatedPage);
      ctx.revealedFragments.delete(`${page.id}::${span.payload}`);
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
      return {
        ok: true,
        plaintext: secret.plaintext,
        page: { ...updatedPage },
      };
    }
    ctx.revealedFragments.set(`${page.id}::${span.payload}`, secret.plaintext);
    return {
      ok: true,
      plaintext: secret.plaintext,
    };
    },

    'backups.list': () => {
    return {
      enabled: ctx.backupsEnabled,
      folder: ctx.backupsFolder,
      keep: ctx.backupsKeep,
      interval: ctx.backupsInterval,
      skipIfUnchanged: ctx.backupsSkipIfUnchanged,
      ...(ctx.backupsLastAt ? { lastBackupAt: ctx.backupsLastAt } : {}),
      backups: ctx.backups.map((b) => ({ ...b })),
    };
    },

    'backups.create': () => {
    ctx.backupSeq += 1;
    const hh = String(14).padStart(2, '0');
    const mm = String(Math.min(59, ctx.backupSeq)).padStart(2, '0');
    const created: BackupEntry = {
      name: `brulion-2026-12-07-${hh}${mm}.zip`,
      createdAt: `2026-12-07 ${hh}:${mm}`,
      sizeBytes: 4_850_000 + ctx.backupSeq * 4096,
      complete: true,
    };
    ctx.backups = [created, ...ctx.backups].slice(0, ctx.backupsKeep);
    ctx.backupsLastAt = created.createdAt;
    const message =
      ctx.settings.language === 'en'
        ? `Backup created: ${created.name}`
        : ctx.settings.language === 'de'
          ? `Sicherung erstellt: ${created.name}`
          : `Utworzono kopię zapasową: ${created.name}`;
    return { created: true, backup: { ...created }, message };
    },

    'backups.saveConfig': (params) => {
    const p = params as RpcParams<'backups.saveConfig'>;
    if (typeof p.enabled === 'boolean') ctx.backupsEnabled = p.enabled;
    if (p.interval === 'off' || p.interval === 'daily' || p.interval === 'weekly') {
      ctx.backupsInterval = p.interval;
      if (p.interval === 'off') ctx.backupsEnabled = false;
    }
    if (typeof p.keep === 'number' && Number.isFinite(p.keep)) {
      ctx.backupsKeep = Math.min(100, Math.max(1, Math.floor(p.keep)));
    }
    if (typeof p.folder === 'string') {
      const trimmed = p.folder.trim();
      ctx.backupsFolder = trimmed.length > 0 ? trimmed : '~/Brulion/.brulion-backups';
    }
    if (typeof p.skipIfUnchanged === 'boolean') {
      ctx.backupsSkipIfUnchanged = p.skipIfUnchanged;
    }
    return {
      enabled: ctx.backupsEnabled,
      folder: ctx.backupsFolder,
      keep: ctx.backupsKeep,
      interval: ctx.backupsInterval,
      skipIfUnchanged: ctx.backupsSkipIfUnchanged,
      ...(ctx.backupsLastAt ? { lastBackupAt: ctx.backupsLastAt } : {}),
      backups: ctx.backups.map((b) => ({ ...b })),
    };
    },

    'backups.delete': (params) => {
    const p = params as RpcParams<'backups.delete'>;
    const before = ctx.backups.length;
    ctx.backups = ctx.backups.filter((b) => b.name !== p.backupName);
    return {
      deleted: ctx.backups.length < before,
      list: {
        enabled: ctx.backupsEnabled,
        folder: ctx.backupsFolder,
        keep: ctx.backupsKeep,
        interval: ctx.backupsInterval,
        skipIfUnchanged: ctx.backupsSkipIfUnchanged,
        ...(ctx.backupsLastAt ? { lastBackupAt: ctx.backupsLastAt } : {}),
        backups: ctx.backups.map((b) => ({ ...b })),
      },
    };
    },

    'backups.runScheduled': () => {
    if (!ctx.backupsEnabled || ctx.backupsInterval === 'off') {
      return {
        decision: 'off',
        created: false,
        message: 'Automatic backups are off',
      };
    }
    ctx.backupSeq += 1;
    const created: BackupEntry = {
      name: `brulion-auto-2026-12-07-03${String(ctx.backupSeq).padStart(2, '0')}.zip`,
      createdAt: '2026-12-07 03:00',
      sizeBytes: 4_900_000 + ctx.backupSeq * 1024,
      complete: true,
    };
    ctx.backups = [created, ...ctx.backups].slice(0, ctx.backupsKeep);
    ctx.backupsLastAt = created.createdAt;
    return {
      decision: 'create',
      created: true,
      backup: { ...created },
      message: `Scheduled backup created: ${created.name}`,
    };
    },

    'backups.restoreFromFile': (params) => {
    const p = params as RpcParams<'backups.restoreFromFile'>;
    const foreignVault = p.filePath.includes('foreign');
    if (foreignVault && !p.dryRun && !p.allowForeignVault) {
      return {
        ok: false,
        dryRun: false,
        restoredFiles: 0,
        trashedFiles: 0,
        addedFiles: 2,
        overwrittenFiles: ctx.pages.size,
        foreignVault: true,
        message: 'Archive belongs to a different notebook',
      };
    }
    const safetyBackupName =
      !p.dryRun && p.createSafetyBackup !== false
        ? `pre-restore-2026-12-07-${String(++ctx.backupSeq).padStart(4, '0')}.zip`
        : undefined;
    if (safetyBackupName) {
      ctx.backups = [
        {
          name: safetyBackupName,
          createdAt: '2026-12-07 15:00',
          sizeBytes: 4_800_000,
          complete: true,
        },
        ...ctx.backups,
      ];
    }
    return {
      ok: true,
      dryRun: Boolean(p.dryRun),
      restoredFiles: ctx.pages.size,
      trashedFiles: 1,
      addedFiles: 2,
      overwrittenFiles: Math.max(0, ctx.pages.size - 2),
      foreignVault,
      ...(safetyBackupName ? { safetyBackupName } : {}),
      message: `Restored ${p.filePath}`,
    };
    },

    'backups.restore': (params) => {
    const p = params as RpcParams<'backups.restore'>;
    const safetyBackupName = !p.dryRun
      ? `pre-restore-2026-12-07-${String(++ctx.backupSeq).padStart(4, '0')}.zip`
      : undefined;
    if (safetyBackupName) {
      ctx.backups = [
        {
          name: safetyBackupName,
          createdAt: '2026-12-07 15:00',
          sizeBytes: 4_800_000,
          complete: true,
        },
        ...ctx.backups,
      ];
    }
    return {
      ok: true,
      dryRun: Boolean(p.dryRun),
      restoredFiles: ctx.pages.size,
      trashedFiles: 1,
      addedFiles: 2,
      overwrittenFiles: Math.max(0, ctx.pages.size - 2),
      foreignVault: false,
      ...(safetyBackupName ? { safetyBackupName } : {}),
      message: `Restored ${p.backupName}`,
    };
    },

    'trash.list': () => {
    return {
      items: ctx.trashRecords.map((rec) => ({ ...rec.item })),
    };
    },

    'trash.restore': (params) => {
    const p = params as RpcParams<'trash.restore'>;
    const idx = ctx.trashRecords.findIndex((rec) => rec.item.trashPath === p.trashPath);
    if (idx === -1) {
      throw new Error(`Trashed item not found: ${p.trashPath}`);
    }
    const [removed] = ctx.trashRecords.splice(idx, 1);
    const restoredPath = removed!.item.originalPath;
    let restoredPageId: string | undefined;
    if (removed!.page) {
      ctx.pages.set(removed!.page.id, removed!.page);
      restoredPageId = removed!.page.id;
    } else if (restoredPath.endsWith('.md')) {
      const newId = ctx.nextId('page-restored');
      const content = `# ${removed!.item.title}\n\nPrzywrócono z kosza.`;
      ctx.pages.set(newId, {
        id: newId,
        title: removed!.item.title,
        folderId: 'folder-notes',
        folderName: 'Notatki',
        mode: 'outline',
        favorite: false,
        updatedAt: 'teraz',
        properties: [],
        tags: [],
        blocks: recomputeBlockMeta(markdownToBlocks(newId, content)),
        content,
      });
      restoredPageId = newId;
    }
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return {
      restoredPath,
      ...(restoredPageId ? { pageId: restoredPageId } : {}),
    };
    },

    'trash.deletePermanent': (params) => {
    const p = params as RpcParams<'trash.deletePermanent'>;
    const idx = ctx.trashRecords.findIndex((rec) => rec.item.trashPath === p.trashPath);
    if (idx === -1) {
      throw new Error(`Trashed item not found: ${p.trashPath}`);
    }
    ctx.trashRecords.splice(idx, 1);
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { ok: true };
    },

    'trash.empty': () => {
    const removedCount = ctx.trashRecords.length;
    ctx.trashRecords = [];
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    return { removedCount };
    },

    'history.list': (params) => {
    const p = params as RpcParams<'history.list'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const list = ctx.historyStore.get(page.id) ?? [];
    return {
      pageId: page.id,
      path: page.id,
      entries: list.map((s) => ({ ...s.entry })),
    };
    },

    'history.read': (params) => {
    const p = params as RpcParams<'history.read'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const list = ctx.historyStore.get(page.id) ?? [];
    const found = list.find((s) => s.entry.id === p.snapshotId);
    if (!found) {
      throw new Error(`Snapshot not found: ${p.snapshotId}`);
    }
    return {
      snapshotId: found.entry.id,
      content: found.content,
      currentContent: page.content,
      diffLines: computeMockLineDiff(found.content, page.content),
    };
    },

    'history.restore': (params) => {
    const p = params as RpcParams<'history.restore'>;
    const page = ctx.getPageOrThrow(p.pageId);
    const list = ctx.historyStore.get(page.id) ?? [];
    const found = list.find((s) => s.entry.id === p.snapshotId);
    if (!found) {
      throw new Error(`Snapshot not found: ${p.snapshotId}`);
    }
    ctx.recordPageHistory(page.id, page.content, 'restore');
    const restoredBlocks = recomputeBlockMeta(markdownToBlocks(page.id, found.content));
    const updated: PageDetail = {
      ...page,
      content: found.content,
      blocks: restoredBlocks,
      updatedAt: 'teraz',
    };
    ctx.pages.set(page.id, updated);
    ctx.emit({
      type: 'vault.changed',
      vaultPath: ctx.vaultPath,
      reason: page.folderId === 'folder-journals' ? 'journal' : 'pages',
    });
    return { ...updated };
    },

    'cleanup.scan': () => {
    const items: CleanupItemDto[] = [];
    for (const extra of ctx.cleanupOrphanAttachments) {
      items.push({ ...extra });
    }
    for (const candidate of ctx.pages.values()) {
      if (candidate.folderId === 'folder-journals' || candidate.folderId === 'folder-templates') {
        continue;
      }
      const hasOutgoing = candidate.blocks.some(
        (b) => (b.links?.length ?? 0) > 0 || /\[\[[^\]]+\]\]/.test(b.text),
      );
      if (hasOutgoing) continue;
      let hasIncoming = false;
      for (const other of ctx.pages.values()) {
        if (other.id === candidate.id) continue;
        if (other.blocks.some((b) => b.text.includes(`[[${candidate.title}]]`))) {
          hasIncoming = true;
          break;
        }
      }
      if (!hasIncoming) {
        items.push({
          path: candidate.id,
          title: candidate.title,
          kind: 'orphanPage',
          sizeBytes: Math.max(64, candidate.content.length),
        });
      }
    }
    const totalBytes = items.reduce((sum, item) => sum + item.sizeBytes, 0);
    return {
      items,
      totalBytes,
      unread: [],
      lockedNotes: 0,
      withheld: 0,
      uncertain: false,
    };
    },

    'cleanup.trash': (params) => {
    const p = params as RpcParams<'cleanup.trash'>;
    const trashedPaths: string[] = [];
    for (const targetPath of p.paths) {
      const attIdx = ctx.cleanupOrphanAttachments.findIndex((a) => a.path === targetPath);
      if (attIdx !== -1) {
        const [att] = ctx.cleanupOrphanAttachments.splice(attIdx, 1);
        ctx.trashRecords.unshift({
          item: {
            trashPath: `.trash/${att!.title} (20261207-140500)`,
            originalPath: att!.path,
            title: att!.title,
            deletedAt: '2026-12-07 14:05',
            sizeBytes: att!.sizeBytes,
          },
        });
        trashedPaths.push(targetPath);
        continue;
      }
      const orphanPage = ctx.pages.get(targetPath);
      if (orphanPage) {
        ctx.pages.delete(targetPath);
        ctx.trashRecords.unshift({
          item: {
            trashPath: `.trash/${orphanPage.title} (20261207-140500).md`,
            originalPath: `${orphanPage.title}.md`,
            title: orphanPage.title,
            deletedAt: '2026-12-07 14:05',
            sizeBytes: Math.max(64, orphanPage.content.length),
          },
          page: orphanPage,
        });
        trashedPaths.push(targetPath);
      }
    }
    if (trashedPaths.length > 0) {
      ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'pages' });
    }
    return {
      trashedCount: trashedPaths.length,
      trashedPaths,
      failedPaths: [],
      needsConfirmation: false,
      keptPaths: p.paths.filter((path) => ctx.pages.has(path) && !trashedPaths.includes(path)),
    };
    },

    'notifications.list': () => {
    const unreadCount = ctx.notifications.filter((n) => !n.read).length;
    return {
      unreadCount,
      items: ctx.notifications.map((n) => ({
        ...n,
        target: n.target ? { ...n.target } : undefined,
      })),
    };
    },

    'notifications.markAllRead': () => {
    ctx.notifications = ctx.notifications.map((n) => ({ ...n, read: true }));
    return { unreadCount: 0 };
    },

    'reminders.snooze': () => {
    return { snoozed: true };
    },

    'reminders.dismissMissed': (params) => {
    const p = (params ?? {}) as RpcParams<'reminders.dismissMissed'>;
    const targets = [
      ...(p.id?.trim() ? [p.id.trim()] : []),
      ...(p.ids ?? []).map((s) => s.trim()).filter(Boolean),
    ];
    if (targets.length === 0) {
      const added = ctx.dismissedMissedIds.has('missed-1') ? 0 : 1;
      ctx.dismissedMissedIds.add('missed-1');
      return { dismissed: added };
    }
    let added = 0;
    for (const id of targets) {
      if (!ctx.dismissedMissedIds.has(id)) {
        ctx.dismissedMissedIds.add(id);
        added += 1;
      }
    }
    return { dismissed: added };
    },
  };
}
