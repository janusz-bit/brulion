import { convertFileSrc } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  automationUriExecute,
  automationUriPreview,
  automationUriStatus,
  diagLogEvent,
  isTauriRuntime,
  normalizeRpcError,
  offlineArchiveUrl,
  publishAndroidWidgetSnapshot,
  refreshAndroidShortcuts,
  scheduleAndroidBackgroundCheck,
  setAndroidAgentService,
  setAndroidSecureWindow,
  subscribeAndroidAgentStop,
  subscribeAndroidAutomationUri,
  subscribeAndroidShare,
  subscribeAndroidWidgetInbox,
  takeAndroidAutomationUri,
  takeAndroidSharePayload,
  type AndroidSharePayload,
  type AndroidSharedFileDto,
  type AutomationUriExecuteDto,
  type AutomationUriPreviewDto,
  type BrulionClient,
  type DestinationKind,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  agentServiceState,
  forgetEndedStops,
  refreshRemoteRuns,
  runningAgentLabel,
  stopRunningAgents,
  useAgentActivity,
  useRunningAgents,
  useWorkingAgents,
  type AgentServiceState,
} from './agentActivity';
import {
  applyAndroidWidgetInbox,
  widgetInboxSavedCount,
  widgetInboxSummaryItems,
} from './widgetInbox';
import {
  AndroidShareSheet,
  type AndroidInboxSummaryItem,
  type AndroidShareSaveRequest,
} from './AndroidShareSheet';
import { installAndroidRetire } from './androidRetire';
import {
  saveShareToVault,
  ShareEmptyError,
  undoShareSave,
  type ShareSaved,
} from './androidShareSave';
import { saveOpenFields } from './draftFlush';
import { extractArchivableStandaloneUrl } from './offlineArchiveTrigger';

/** How long the startup syncs below wait, so the journal's first frames are not shared with them. */
const STARTUP_SYNC_DEFER_MS = 400;

/** Debounce window for coalescing rapid in-app edits into a single Android widget snapshot publish. */
const WIDGET_REFRESH_DEBOUNCE_MS = 450;

/** How often remote runs are looked at while no Agents view does; as often as the view itself. */
const REMOTE_FOLLOW_MS = 8000;

/**
 * Runs `task` once the WebView has had a moment (and an idle slice) after it was asked for —
 * for the bridge calls that nothing on screen waits for (launcher shortcuts, the widget's
 * snapshot, the background check's schedule). Returns the cancel for effect cleanup.
 */
export function deferStartupSync(task: () => void): () => void {
  let idle: number | null = null;
  const timer = window.setTimeout(() => {
    if (typeof window.requestIdleCallback === 'function') {
      idle = window.requestIdleCallback(task, { timeout: 1500 });
    } else {
      task();
    }
  }, STARTUP_SYNC_DEFER_MS);
  return () => {
    window.clearTimeout(timer);
    if (idle !== null && typeof window.cancelIdleCallback === 'function') {
      window.cancelIdleCallback(idle);
    }
  };
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

function sanitizeAttachmentName(name: string): string {
  const base = name.split(/[\\/]/).pop()?.trim() || 'attachment';
  return base.replace(/[^\p{L}\p{N}._-]+/gu, '-').replace(/^-+|-+$/g, '') || 'attachment';
}

function formatShareErrorWithSkipped(
  baseError: string | undefined,
  skippedFiles: AndroidSharedFileDto[],
): string {
  const message = baseError?.trim() || 'error';
  const skippedNames = skippedFiles
    .map((f) => f.name?.trim())
    .filter((name): name is string => Boolean(name));
  if (skippedNames.length === 0) return message;
  const missing = skippedNames.filter((name) => !message.includes(name));
  if (missing.length === 0) return message;
  return `${message} (${missing.join(', ')})`;
}

async function importSharedFileToVault(
  client: BrulionClient,
  file: AndroidSharedFileDto,
  forPageId?: string,
): Promise<string> {
  const label = file.name?.trim() || file.path?.split(/[\\/]/).pop()?.trim() || 'attachment';
  const rawPath = file.path?.trim() ?? '';
  if (!rawPath) {
    throw new Error(`Missing file path for "${label}"`);
  }

  // Already a vault-relative asset path.
  if (rawPath.startsWith('assets/') && !rawPath.includes('..')) {
    return `- ![[${rawPath}]]`;
  }

  let base64Data: string | null = null;
  if (rawPath.startsWith('data:')) {
    const comma = rawPath.indexOf(',');
    if (comma === -1 || !rawPath.slice(0, comma).includes(';base64')) {
      throw new Error(`Unsupported data URL for "${label}"`);
    }
    base64Data = rawPath.slice(comma + 1);
  } else {
    if (typeof fetch !== 'function') {
      throw new Error(`Cannot read shared file "${label}": fetch is unavailable`);
    }
    const cleanFsPath = rawPath.replace(/^file:\/\//i, '');
    const fetchUrl =
      /^(?:blob:|asset:|https?:)/i.test(rawPath)
        ? rawPath
        : isTauriRuntime()
          ? convertFileSrc(cleanFsPath)
          : null;
    if (!fetchUrl) {
      throw new Error(`Cannot resolve shared file URL for "${label}"`);
    }
    const resp = await fetch(fetchUrl);
    if (!resp.ok) {
      throw new Error(`Could not read shared file "${label}" (HTTP ${resp.status})`);
    }
    const buf = await resp.arrayBuffer();
    if (buf.byteLength === 0) {
      throw new Error(`Shared file "${label}" is empty`);
    }
    base64Data = arrayBufferToBase64(buf);
  }

  if (!base64Data) {
    throw new Error(`Shared file "${label}" has no data`);
  }

  // (Not `pageId`: its link goes into the page with the rest of the share.)
  const saved = await client.call('page.saveAttachment', {
    filename: sanitizeAttachmentName(label),
    base64Data,
    ...(forPageId ? { forPageId } : {}),
  });
  if (saved.embedMarkdown) {
    return `- ${saved.embedMarkdown}`;
  }
  if (saved.path) {
    return `- [${label}](${saved.path})`;
  }
  throw new Error(`Could not save attachment "${label}"`);
}

async function formatShareContentWithAssets(
  client: BrulionClient,
  req: AndroidShareSaveRequest,
  forPageId?: string,
): Promise<string> {
  const lines: string[] = [];
  const trimmed = req.text.trim();
  const autoArchive = useAppStore.getState().settings?.autoSaveLinksOffline === true;
  if (req.files.length === 0 && autoArchive) {
    const candidate = extractArchivableStandaloneUrl(trimmed || req.url || '');
    if (candidate) {
      const archived = await offlineArchiveUrl(candidate, {
        isAuto: true,
        pagePath: forPageId,
      });
      if (archived.ok && archived.markdown) {
        return archived.markdown.trim();
      }
    }
  }
  if (trimmed) {
    lines.push(trimmed);
  } else if (req.url) {
    lines.push(req.url);
  }
  for (const file of req.files) {
    lines.push(await importSharedFileToVault(client, file, forPageId));
  }
  return lines.join('\n').trim();
}

export interface AndroidAutomationRunResult {
  ok: boolean;
  action: string;
  error?: string;
  path?: string;
  /** 1-based line number reported to Android `ACTION_RESULT` consumers. */
  line?: number;
  kind?: string;
  message?: string;
  keyed?: boolean;
}

interface ParsedBrulionUri {
  rawUri: string;
  scheme: string;
  action: string;
  tailPath: string;
  searchParams: URLSearchParams;
}

interface PendingUriConfirmation {
  execUri: string;
  canonicalAction: string;
  shouldOpenAfterWrite: boolean;
  hasKeyParam: boolean;
  preview: AutomationUriPreviewDto;
}

function decodeUriSegment(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

function parseIncomingBrulionUri(rawUri: string): ParsedBrulionUri | null {
  const trimmed = rawUri.trim();
  const schemeMatch = /^(web\+brulion|brulion):/i.exec(trimmed);
  if (!schemeMatch) return null;
  const scheme = schemeMatch[1]!.toLowerCase();
  const afterScheme = trimmed.slice(schemeMatch[0].length).replace(/^\/+/, '');
  const withoutHash = afterScheme.split('#')[0] ?? '';
  const qIndex = withoutHash.indexOf('?');
  const rawPath = qIndex >= 0 ? withoutHash.slice(0, qIndex) : withoutHash;
  const rawQuery = qIndex >= 0 ? withoutHash.slice(qIndex + 1) : '';
  const segments = rawPath.split('/').filter(Boolean);
  if (segments[0]?.toLowerCase() === 'x-callback-url') {
    segments.shift();
  }
  const action = decodeUriSegment(segments[0] ?? '')
    .trim()
    .toLowerCase();
  if (!action) return null;
  const tailPath = segments.slice(1).map(decodeUriSegment).join('/').trim();
  return {
    rawUri: trimmed,
    scheme,
    action,
    tailPath,
    searchParams: new URLSearchParams(rawQuery),
  };
}

function localTodayIso(): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function serializeQueryEntries(entries: Array<[string, string]>): string {
  if (entries.length === 0) return '';
  return `?${entries
    .map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`)
    .join('&')}`;
}

function canonicalActionName(action: string): string {
  switch (action) {
    case 'add-task':
      return 'task';
    case 'note':
    case 'add-note':
      return 'append';
    case 'today':
    case 'journal':
      return 'daily';
    case 'create':
      return 'new';
    case 'command':
      return 'run';
    case 'tasks':
    case 'calendar':
      return 'view';
    default:
      return action;
  }
}

function normalizeUriForExecution(parsed: ParsedBrulionUri): {
  execUri: string;
  canonicalAction: string;
} {
  const canonicalAction = canonicalActionName(parsed.action);
  const scheme = parsed.scheme || 'brulion';

  if (parsed.action === 'task' || parsed.action === 'add-task') {
    if (parsed.action === 'task' && !parsed.searchParams.has('time')) {
      return { execUri: parsed.rawUri, canonicalAction: 'task' };
    }
    const timeVal = (parsed.searchParams.get('time') ?? '').trim();
    const remindVal = (parsed.searchParams.get('remind') ?? '').trim();
    const dueVal = (
      parsed.searchParams.get('due') ??
      parsed.searchParams.get('date') ??
      ''
    ).trim();
    const entries: Array<[string, string]> = [];
    let wroteRemind = false;
    for (const [k, v] of parsed.searchParams.entries()) {
      const lower = k.toLowerCase();
      if (lower === 'time') continue;
      if (lower === 'remind' && timeVal && /^\d{4}-\d{2}-\d{2}$/.test(remindVal)) {
        entries.push([k, `${remindVal} ${timeVal}`]);
        wroteRemind = true;
      } else {
        if (lower === 'remind') wroteRemind = true;
        entries.push([k, v]);
      }
    }
    if (timeVal && !wroteRemind) {
      entries.push(['remind', `${dueVal || localTodayIso()} ${timeVal}`]);
    }
    if (parsed.tailPath && !parsed.searchParams.has('page')) {
      entries.unshift(['page', parsed.tailPath]);
    }
    return {
      execUri: `${scheme}://task${serializeQueryEntries(entries)}`,
      canonicalAction: 'task',
    };
  }

  if (parsed.action === 'note' || parsed.action === 'add-note') {
    const entries = Array.from(parsed.searchParams.entries());
    if (parsed.tailPath && !parsed.searchParams.has('page')) {
      entries.unshift(['page', parsed.tailPath]);
    }
    return {
      execUri: `${scheme}://append${serializeQueryEntries(entries)}`,
      canonicalAction: 'append',
    };
  }

  if (parsed.action === 'tasks' || parsed.action === 'calendar') {
    const entries: Array<[string, string]> = [['name', parsed.action]];
    for (const [k, v] of parsed.searchParams.entries()) {
      if (k.toLowerCase() === 'name' || k.toLowerCase() === 'view') continue;
      entries.push([k, v]);
    }
    return {
      execUri: `${scheme}://view${serializeQueryEntries(entries)}`,
      canonicalAction: 'view',
    };
  }

  if (
    parsed.action === 'capture' &&
    !parsed.searchParams.has('text') &&
    parsed.searchParams.has('content')
  ) {
    const entries: Array<[string, string]> = [];
    for (const [k, v] of parsed.searchParams.entries()) {
      entries.push([k.toLowerCase() === 'content' ? 'text' : k, v]);
    }
    return {
      execUri: `${scheme}://capture${serializeQueryEntries(entries)}`,
      canonicalAction: 'capture',
    };
  }

  return { execUri: parsed.rawUri, canonicalAction };
}

function extractPairOfferFromUri(
  parsed: ParsedBrulionUri,
  allowNested = true,
): { host?: string; code?: string; raw?: string } | null {
  const rawParam = (
    parsed.searchParams.get('raw') ??
    parsed.searchParams.get('offer') ??
    ''
  ).trim();
  let host = (
    parsed.searchParams.get('url') ??
    parsed.searchParams.get('host') ??
    parsed.searchParams.get('address') ??
    parsed.searchParams.get('addr') ??
    parsed.tailPath ??
    ''
  ).trim();
  let code = (
    parsed.searchParams.get('code') ??
    parsed.searchParams.get('token') ??
    ''
  ).trim();
  const name = (parsed.searchParams.get('name') ?? '').trim();
  const agents = (parsed.searchParams.get('agents') ?? '').trim();

  if (allowNested && !host && !code && rawParam) {
    const nested = parseIncomingBrulionUri(rawParam);
    if (nested && nested.action === 'pair') {
      const nestedOffer = extractPairOfferFromUri(nested, false);
      if (nestedOffer?.host) host = nestedOffer.host;
      if (nestedOffer?.code) code = nestedOffer.code;
    }
  }

  let raw = '';
  if (rawParam) {
    raw = rawParam;
  } else if (host) {
    if (code || name || agents) {
      const extras = [
        `url=${encodeURIComponent(host)}`,
        ...(code ? [`code=${encodeURIComponent(code)}`] : []),
        ...(name ? [`name=${encodeURIComponent(name)}`] : []),
        ...(agents ? [`agents=${encodeURIComponent(agents)}`] : []),
      ];
      raw = `brulion://pair?${extras.join('&')}`;
    } else {
      raw = host;
    }
  } else if (code) {
    raw = code;
  }

  if (!host && !code && !raw) return null;
  return {
    ...(host ? { host } : {}),
    ...(code ? { code } : {}),
    ...(raw ? { raw } : {}),
  };
}

function shouldOpenWrittenNote(canonicalAction: string, params: URLSearchParams): boolean {
  const defaultOpen = canonicalAction === 'new';
  if (!params.has('open')) return defaultOpen;
  const raw = (params.get('open') ?? '').trim().toLowerCase();
  if (raw === '' || raw === '1' || raw === 'yes' || raw === 'true' || raw === 'on' || raw === 'tak') {
    return true;
  }
  if (raw === '0' || raw === 'no' || raw === 'false' || raw === 'off' || raw === 'nie') {
    return false;
  }
  return defaultOpen;
}

function extractAutomationErrorCode(message: string): string {
  const trimmed = message.trim();
  if (trimmed === 'Confirmation required before writing') return 'confirm_required';
  const policyMatch = /Refused by policy \(([a-z0-9_]+)\)/i.exec(trimmed);
  if (policyMatch?.[1]) return policyMatch[1].toLowerCase();
  const invalidMatch = /Invalid URI:\s*([a-z0-9_]+)/i.exec(trimmed);
  if (invalidMatch?.[1]) return invalidMatch[1].toLowerCase();
  if (/Open a vault before executing/i.test(trimmed)) return 'no_notebook';
  const planMatch = /^([a-z0-9_]+):/i.exec(trimmed);
  if (planMatch?.[1]) return planMatch[1].toLowerCase();
  return 'failed';
}

const DIRECT_VIEW_DESTINATIONS = new Set<DestinationKind>([
  'calendar',
  'tasks',
  'habits',
  'graph',
  'search',
  'allPages',
  'tags',
]);

export function AndroidPlatformBridge() {
  const { t, language } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const client = useAppStore((s) => s.client);
  const ready = useAppStore((s) => s.ready);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const widgetRevision = useAppStore((s) => s.widgetRevision);
  const settings = useAppStore((s) => s.settings);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const activePage = useAppStore((s) => s.activePage);
  const workingAgents = useWorkingAgents();
  const runningAgents = useRunningAgents();
  const stoppedAgents = useAgentActivity((s) => s.stopped);
  // Remote threads run and no Agents view looks at their devices any more.
  const followRemoteRuns = useAgentActivity((s) => s.watchers === 0 && s.remoteRuns.length > 0);
  const navigate = useAppStore((s) => s.navigate);
  const openPage = useAppStore((s) => s.openPage);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [shareQueue, setShareQueue] = useState<AndroidSharePayload[]>([]);
  const [shareSaving, setShareSaving] = useState(false);
  const [shareError, setShareError] = useState<string | null>(null);
  const [failedImmediateShare, setFailedImmediateShare] = useState<AndroidSharePayload | null>(
    null,
  );
  const [summaryItems, setSummaryItems] = useState<AndroidInboxSummaryItem[]>([]);
  const [summaryOpen, setSummaryOpen] = useState(false);
  const [pendingUriConfirm, setPendingUriConfirm] = useState<PendingUriConfirmation | null>(null);
  const [uriConfirmBusy, setUriConfirmBusy] = useState(false);
  const [uriConfirmError, setUriConfirmError] = useState<string | null>(null);
  /** The failed widget entries the summary sheet shows, and those it was closed on. */
  const shownFailedIdsRef = useRef<string[]>([]);
  const dismissedFailedIdsRef = useRef(new Set<string>());
  const immediateInFlightRef = useRef<AndroidSharePayload | null>(null);
  const mountedRef = useRef(true);
  const widgetStartupCancelRef = useRef<(() => void) | null>(null);
  const widgetDebounceTimerRef = useRef<number | null>(null);
  const widgetDirtyRef = useRef(false);
  const widgetPublishKeyRef = useRef<string | null>(null);
  const widgetPublishedRevisionRef = useRef(widgetRevision);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const isAndroid = platform === 'android';

  // 1. Sync FLAG_SECURE and Android 13+ recents screenshot protection with screenSecurity & lock status.
  useEffect(() => {
    if (!isAndroid) return;
    const mode = settings?.screenSecurity ?? 'off';
    const secure = mode === 'always' || (mode === 'whileLocked' && lockStatus.locked);
    const hideRecents = mode !== 'off' || lockStatus.pinConfigured;
    void setAndroidSecureWindow(secure, hideRecents);
  }, [isAndroid, settings?.screenSecurity, lockStatus.locked, lockStatus.pinConfigured]);

  // 1b. Schedule Android background check on startup and whenever its setting changes.
  useEffect(() => {
    if (!isAndroid || !settings) return;
    const enabled = settings.androidBackgroundCheckEnabled !== false;
    const intervalMinutes = settings.androidBackgroundCheckMinutes;
    return deferStartupSync(() => {
      void scheduleAndroidBackgroundCheck(enabled, intervalMinutes).catch(() => {});
    });
  }, [isAndroid, settings, settings?.androidBackgroundCheckEnabled, settings?.androidBackgroundCheckMinutes]);

  // 2. Keep dynamic launcher shortcuts synced with localized labels, and the plugin with the
  // in-app language for its own notifications, alarms and toasts.
  useEffect(() => {
    if (!isAndroid) return;
    return deferStartupSync(() => {
      void refreshAndroidShortcuts({
        noteLabel: t('androidSetTileQuickNote'),
        taskLabel: t('androidSetTileQuickTask'),
        todayLabel: t('androidSetShortcutToday'),
        searchLabel: t('androidSetShortcutSearch'),
        language,
      });
    });
  }, [isAndroid, language, t]);

  // 3. Keep foreground AgentService synced with the agents at work — this device's own turns and
  // the running threads of paired devices — when enabled.
  const agentServiceKey = JSON.stringify(
    agentServiceState(
      runningAgents,
      settings?.androidAgentServiceEnabled !== false,
      lockStatus.locked,
      t,
    ),
  );
  useEffect(() => {
    if (!isAndroid) return;
    let refused = false;
    const sync = () => {
      refused = false;
      setAndroidAgentService(JSON.parse(agentServiceKey) as AgentServiceState).catch(() => {
        refused = true;
      });
    };
    // Android refuses to start the service from the background: tried again once on screen.
    const onVisible = () => {
      if (refused && document.visibilityState === 'visible') sync();
    };
    sync();
    document.addEventListener('visibilitychange', onVisible);
    return () => document.removeEventListener('visibilitychange', onVisible);
  }, [isAndroid, agentServiceKey]);

  // 3b. Follow remote runs after the Agents view closed, so that their end ends the service.
  useEffect(() => {
    if (!isAndroid || !followRemoteRuns) return;
    const timer = window.setInterval(() => {
      void refreshRemoteRuns();
    }, REMOTE_FOLLOW_MS);
    return () => window.clearInterval(timer);
  }, [isAndroid, followRemoteRuns]);

  // 3c. The notification's Stop ends the turns it shows.
  const runningAgentsRef = useRef(runningAgents);
  useEffect(() => {
    runningAgentsRef.current = runningAgents;
  }, [runningAgents]);

  useEffect(() => {
    forgetEndedStops(workingAgents);
  }, [workingAgents, stoppedAgents]);

  useEffect(() => {
    if (!isAndroid) return;
    return subscribeAndroidAgentStop(() => {
      void stopRunningAgents(runningAgentsRef.current).then((failed) => {
        if (failed.length === 0) return;
        pushToast({
          id: `android-agent-stop-${Date.now()}`,
          message: t('androidAgentNotifStopFailed', {
            name: failed.map(runningAgentLabel).join(', '),
          }),
          tone: 'danger',
        });
      });
    });
  }, [isAndroid, pushToast, t]);

  const clearWidgetTimers = useCallback(() => {
    if (widgetStartupCancelRef.current) {
      widgetStartupCancelRef.current();
      widgetStartupCancelRef.current = null;
    }
    if (widgetDebounceTimerRef.current !== null) {
      window.clearTimeout(widgetDebounceTimerRef.current);
      widgetDebounceTimerRef.current = null;
    }
  }, []);

  useEffect(() => clearWidgetTimers, [clearWidgetTimers]);

  // 4. Publish updated widget snapshot on vault/lock change and debounced in-app edits on Android.
  // Never overwrite widgets with Docs vault data while viewing Docs.
  const publishWidgets = useCallback(async () => {
    const state = useAppStore.getState();
    if (!isAndroid || !client || !vaultPath || isDocsVault || state.isDocsVault) return;
    if (widgetDebounceTimerRef.current !== null) {
      window.clearTimeout(widgetDebounceTimerRef.current);
      widgetDebounceTimerRef.current = null;
    }
    widgetDirtyRef.current = false;
    widgetPublishedRevisionRef.current = state.widgetRevision;
    try {
      const snap = await client.call('widgets.snapshot', { locked: lockStatus.locked });
      const latest = useAppStore.getState();
      if (latest.isDocsVault || latest.vaultPath !== vaultPath || latest.client !== client) {
        return;
      }
      await publishAndroidWidgetSnapshot(snap.snapshotJson);
    } catch {
      // Widget refresh is best-effort; never interrupt foreground navigation.
    }
  }, [isAndroid, client, vaultPath, lockStatus.locked, isDocsVault]);

  useEffect(() => {
    if (!isAndroid || !client || !vaultPath) {
      clearWidgetTimers();
      widgetDirtyRef.current = false;
      widgetPublishKeyRef.current = null;
      return;
    }

    const nextKey = `${vaultPath}|${lockStatus.locked}|${isDocsVault}`;
    const prevKey = widgetPublishKeyRef.current;

    if (nextKey !== prevKey) {
      widgetPublishKeyRef.current = nextKey;
      widgetPublishedRevisionRef.current = widgetRevision;
      clearWidgetTimers();
      if (isDocsVault) {
        widgetDirtyRef.current = false;
        return;
      }
      widgetDirtyRef.current = prevKey !== null && prevKey.endsWith('|true');
      widgetStartupCancelRef.current = deferStartupSync(() => {
        widgetStartupCancelRef.current = null;
        void publishWidgets();
      });
      return;
    }

    if (isDocsVault || lockStatus.locked) {
      clearWidgetTimers();
      widgetDirtyRef.current = false;
      return;
    }

    if (widgetRevision !== widgetPublishedRevisionRef.current) {
      widgetDirtyRef.current = true;
      if (widgetDebounceTimerRef.current !== null) {
        window.clearTimeout(widgetDebounceTimerRef.current);
      }
      widgetDebounceTimerRef.current = window.setTimeout(() => {
        widgetDebounceTimerRef.current = null;
        void publishWidgets();
      }, WIDGET_REFRESH_DEBOUNCE_MS);
    }
  }, [
    isAndroid,
    client,
    vaultPath,
    lockStatus.locked,
    isDocsVault,
    widgetRevision,
    clearWidgetTimers,
    publishWidgets,
  ]);

  useEffect(() => {
    if (!isAndroid) return;
    const flushPendingWidgets = () => {
      if (!widgetDirtyRef.current) return;
      const state = useAppStore.getState();
      if (!state.client || !state.vaultPath || state.isDocsVault || state.lockStatus.locked) {
        return;
      }
      clearWidgetTimers();
      void publishWidgets();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden' || document.hidden) {
        flushPendingWidgets();
      }
    };
    const onPageHide = () => {
      flushPendingWidgets();
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    window.addEventListener('pagehide', onPageHide);
    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange);
      window.removeEventListener('pagehide', onPageHide);
    };
  }, [isAndroid, clearWidgetTimers, publishWidgets]);

  // 5. Save what the widgets queued for this notebook on boot/unlock and on live
  // widget-inbox-updated events. Failed entries stay queued on the device and are tried again
  // each time; the summary sheet opens for those it was not closed on yet.
  const closeInboxSummary = useCallback(() => {
    shownFailedIdsRef.current = [];
    setSummaryOpen(false);
    setSummaryItems([]);
  }, []);

  useEffect(() => {
    dismissedFailedIdsRef.current.clear();
    closeInboxSummary();
  }, [vaultPath, closeInboxSummary]);

  const drainWidgetInbox = useCallback(
    async (options?: { forceRefresh?: boolean; fromSheet?: boolean }) => {
      if (!isAndroid || !client || !vaultPath || lockStatus.locked || isDocsVault) return;
      try {
        const { result, names } = await applyAndroidWidgetInbox(client, vaultPath);
        if (useAppStore.getState().vaultPath !== vaultPath) return;
        const saved = result ? widgetInboxSavedCount(result) : 0;
        const failedIds = result?.failedIds ?? [];
        if (
          result &&
          failedIds.length > 0 &&
          (options?.fromSheet || failedIds.some((id) => !dismissedFailedIdsRef.current.has(id)))
        ) {
          shownFailedIdsRef.current = failedIds;
          setSummaryItems(widgetInboxSummaryItems(result, t, names));
          setSummaryOpen(true);
        } else {
          if (failedIds.length === 0) closeInboxSummary();
          if (saved > 0 && !options?.fromSheet) {
            pushToast({
              id: `android-widget-inbox-${Date.now()}`,
              message: t('androidShareInboxDone', { count: saved }),
              tone: 'success',
            });
          }
        }
        if (saved > 0 || options?.forceRefresh) {
          await refreshCoreData();
          await publishWidgets();
        }
      } catch {
        // Nothing was removed from the device's queue: the next drain tries it again.
      }
    },
    [
      isAndroid,
      client,
      vaultPath,
      lockStatus.locked,
      isDocsVault,
      pushToast,
      refreshCoreData,
      publishWidgets,
      closeInboxSummary,
      t,
    ],
  );

  useEffect(() => {
    if (!isAndroid || lockStatus.locked) return;
    void drainWidgetInbox();
    return subscribeAndroidWidgetInbox(() => {
      void drainWidgetInbox({ forceRefresh: true });
    });
  }, [isAndroid, lockStatus.locked, drainWidgetInbox]);

  // What the widgets took down on a day that was locked goes into its page once that is open. (It
  // may be yesterday's by now, or an earlier one: any encrypted page that opens is tried.)
  const openEncryptedPages = useAppStore((s) =>
    [s.activePage, s.splitPage]
      .flatMap((page) => (page?.encrypted && page.unlocked ? [page.id] : []))
      .join('\n'),
  );
  useEffect(() => {
    if (openEncryptedPages) void drainWidgetInbox();
  }, [openEncryptedPages, drainWidgetInbox]);

  // 6. Save a share request into Journal, New page, or Current page (with optional Undo support).
  const saveShareRequest = useCallback(
    async (
      req: AndroidShareSaveRequest,
      options: { undoable?: boolean } = {},
    ): Promise<{ ok: boolean; error?: string }> => {
      if (!client) return { ok: false, error: 'Client not ready' };

      try {
        let saved: ShareSaved;
        try {
          saved = await saveShareToVault(client, req, {
            currentPage: activePage ? { id: activePage.id, title: activePage.title } : null,
            formatBody: (forPageId) => formatShareContentWithAssets(client, req, forPageId),
            fallbackTitle: t('androidShareTitlePlaceholder'),
            lockedMessage: (page) => t('androidSharePageLocked', { page }),
          });
        } catch (err) {
          if (err instanceof ShareEmptyError) {
            return { ok: false, error: t('androidShareUnsupported') };
          }
          throw err;
        }
        const openedPageId = saved.pageId;
        const savedTitle = saved.title;

        await refreshCoreData();
        await publishWidgets();

        const toastMsg =
          req.target === 'journal'
            ? t('androidShareSavedJournal')
            : t('androidShareSavedPage', { title: savedTitle });

        if (options.undoable) {
          pushToast({
            id: `android-share-saved-${Date.now()}`,
            message: toastMsg,
            tone: 'success',
            actionLabel: t('commonUndo'),
            onAction: () => {
              void (async () => {
                const outcome = await undoShareSave(client, saved);
                if (outcome === 'undone') await refreshCoreData();
                pushToast({
                  id: `android-share-undone-${Date.now()}`,
                  message:
                    outcome === 'undone'
                      ? t('androidShareUndone')
                      : outcome === 'changed'
                        ? t('androidShareUndoChanged')
                        : t('androidShareUndoFailed'),
                  tone:
                    outcome === 'undone'
                      ? 'neutral'
                      : outcome === 'changed'
                        ? 'warning'
                        : 'danger',
                });
              })();
            },
          });
        } else {
          pushToast({
            id: `android-share-saved-${Date.now()}`,
            message: toastMsg,
            tone: 'success',
            actionLabel: openedPageId ? t('androidShareOpenAction') : undefined,
            onAction: openedPageId
              ? () => {
                  void openPage(openedPageId);
                }
              : undefined,
          });
        }
        return { ok: true };
      } catch (err) {
        return { ok: false, error: err instanceof Error ? err.message : String(err) };
      }
    },
    [activePage, client, openPage, publishWidgets, pushToast, refreshCoreData, t],
  );

  // 7. Receive incoming Android shares (defer while locked; respect Save right away setting).
  const enqueueShare = useCallback((incoming: AndroidSharePayload) => {
    setShareQueue((prev) => [...prev, incoming]);
  }, []);

  useEffect(() => (isAndroid ? installAndroidRetire() : undefined), [isAndroid]);

  // Home, another app, the screen turned off: what is typed is saved now, since Android may end the
  // process without another word, and its field stays open for the one who comes back.
  useEffect(() => {
    if (!isAndroid) return;
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') saveOpenFields();
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => document.removeEventListener('visibilitychange', onVisibilityChange);
  }, [isAndroid]);

  // Not before the notebook is there: an app that starts locked mounts this component anew after
  // the unlock, and the share would be gone with the first one. The plugin keeps it until then.
  useEffect(() => {
    if (!isAndroid || !ready) return;
    void takeAndroidSharePayload().then((pending) => {
      if (pending) enqueueShare(pending);
    });
    return subscribeAndroidShare(enqueueShare);
  }, [isAndroid, ready, enqueueShare]);

  // Auto-save queued shares when unlocked & androidShareImmediate is enabled.
  useEffect(() => {
    if (!isAndroid || lockStatus.locked || !settings?.androidShareImmediate) return;
    const head = shareQueue[0];
    if (
      !head ||
      shareSaving ||
      failedImmediateShare === head ||
      immediateInFlightRef.current === head
    ) {
      return;
    }
    immediateInFlightRef.current = head;
    setShareSaving(true);
    setShareError(null);
    const defaultTarget =
      settings?.androidShareTargetMode === 'newNote' ? 'newPage' : 'journal';
    const validFiles = (head.files ?? []).filter((f) => !f.error && Boolean(f.path || f.name));
    const skippedFiles = (head.files ?? []).filter((f) => Boolean(f.error));
    void saveShareRequest(
      {
        target: defaultTarget,
        title: head.subject?.trim() || t('androidShareTitlePlaceholder'),
        text: head.text ?? '',
        files: validFiles,
      },
      { undoable: true },
    ).then((result) => {
      if (immediateInFlightRef.current === head) {
        immediateInFlightRef.current = null;
      }
      if (!mountedRef.current) return;
      setShareSaving(false);
      if (result.ok) {
        setFailedImmediateShare((prev) => (prev === head ? null : prev));
        setShareQueue((prev) => prev.filter((item) => item !== head));
        if (skippedFiles.length > 0) {
          const skippedMsg = skippedFiles
            .map((f) =>
              f.error === 'tooLarge'
                ? t('androidShareTooLarge', { name: f.name || 'file' })
                : `${f.name || 'file'}: ${t('androidShareUnsupported')}`,
            )
            .join(' · ');
          pushToast({
            id: `android-share-skipped-${Date.now()}`,
            message: skippedMsg,
            tone: 'warning',
          });
        }
      } else {
        const fullError = formatShareErrorWithSkipped(result.error, skippedFiles);
        setShareError(fullError);
        setFailedImmediateShare(head);
        pushToast({
          id: `android-share-failed-${Date.now()}`,
          message: t('androidShareSaveFailed', { error: fullError }),
          tone: 'danger',
        });
      }
    });
  }, [
    isAndroid,
    lockStatus.locked,
    settings?.androidShareImmediate,
    settings?.androidShareTargetMode,
    shareQueue,
    shareSaving,
    failedImmediateShare,
    pushToast,
    saveShareRequest,
    t,
  ]);

  // 8. Route incoming brulion:// automation deep links (including x-callback-url/<action>).
  const applyAutomationRoute = useCallback(
    async (routeJson: string, fallbackPath: string, fallbackLine: number | null) => {
      let route: Record<string, unknown> = {};
      try {
        const parsed = JSON.parse(routeJson || '{}');
        if (parsed && typeof parsed === 'object') {
          route = parsed as Record<string, unknown>;
        }
      } catch {
        route = {};
      }
      const view = typeof route.view === 'string' ? route.view : '';
      const routeDate =
        typeof route.date === 'string' && route.date.trim() ? route.date.trim() : undefined;

      if (view === 'capture') {
        useAppStore.getState().openQuickCapture('');
        return;
      }
      if (view === 'journal' || view === 'journals') {
        await navigate({
          destination: 'journal',
          ...(routeDate ? { date: routeDate } : {}),
        });
        return;
      }
      if (view === 'search') {
        const query = typeof route.query === 'string' ? route.query.trim() : '';
        if (query) {
          void useAppStore.getState().runSearch(query).catch((err) => {
            void diagLogEvent('search', 'warning', `search.query failed: ${normalizeRpcError(err).message}`);
          });
        }
        await navigate({ destination: 'search' });
        return;
      }
      if (view === 'page') {
        const targetPath =
          (typeof route.path === 'string' && route.path.trim()) || fallbackPath.trim();
        const line =
          typeof route.line === 'number' && Number.isFinite(route.line)
            ? route.line
            : fallbackLine;
        const blockId =
          typeof route.blockId === 'string' && route.blockId.trim()
            ? route.blockId.trim()
            : undefined;
        if (targetPath && blockId) {
          await navigate({ destination: 'page', pageId: targetPath, blockId });
        } else if (targetPath) {
          await openPage(
            targetPath,
            typeof line === 'number' && line >= 0 ? { line } : undefined,
          );
        }
        return;
      }
      if (view === 'chat') {
        await navigate({ destination: 'agents' });
        return;
      }
      if (
        view === 'settings' ||
        view === 'sync' ||
        view === 'importExport' ||
        view === 'trash' ||
        view === 'cleanup' ||
        view === 'logs'
      ) {
        await navigate({ destination: 'settings' });
        return;
      }
      if (DIRECT_VIEW_DESTINATIONS.has(view as DestinationKind)) {
        await navigate({
          destination: view as DestinationKind,
          ...(routeDate ? { date: routeDate } : {}),
        });
        return;
      }
      if (fallbackPath.trim()) {
        await openPage(
          fallbackPath.trim(),
          typeof fallbackLine === 'number' && fallbackLine >= 0
            ? { line: fallbackLine }
            : undefined,
        );
      }
    },
    [navigate, openPage],
  );

  const completeExecutedAutomationUri = useCallback(
    async (
      res: AutomationUriExecuteDto,
      canonicalAction: string,
      shouldOpenAfterWrite: boolean,
      hasKeyParam: boolean,
      fromBroadcast: boolean,
    ): Promise<AndroidAutomationRunResult> => {
      const effectiveAction = res.action || canonicalAction;
      const isWrite =
        effectiveAction === 'task' ||
        effectiveAction === 'append' ||
        effectiveAction === 'prepend' ||
        effectiveAction === 'new' ||
        (effectiveAction === 'capture' && Boolean(res.path));

      if (isWrite) {
        await refreshCoreData();
        await publishWidgets();
        if (shouldOpenAfterWrite) {
          await applyAutomationRoute(res.routeJson, res.path, res.line);
          if (!fromBroadcast) {
            pushToast({
              id: `android-uri-done-${Date.now()}`,
              message: t('uriLinkDone'),
              tone: 'success',
            });
          }
        } else if (!fromBroadcast) {
          const targetPath = res.path.trim();
          const jumpLine = res.line;
          pushToast({
            id: `android-uri-done-${Date.now()}`,
            message: targetPath ? `${t('uriLinkDone')}: ${targetPath}` : t('uriLinkDone'),
            tone: 'success',
            actionLabel: targetPath ? t('androidShareOpenAction') : undefined,
            onAction: targetPath
              ? () => {
                  void openPage(
                    targetPath,
                    typeof jumpLine === 'number' && jumpLine >= 0
                      ? { line: jumpLine }
                      : undefined,
                  );
                }
              : undefined,
          });
        }
      } else {
        await applyAutomationRoute(res.routeJson, res.path, res.line);
      }

      return {
        ok: true,
        action: effectiveAction,
        ...(res.path ? { path: res.path } : {}),
        ...(typeof res.line === 'number' ? { line: res.line + 1 } : {}),
        ...(res.message ? { message: res.message } : {}),
        keyed: hasKeyParam,
      };
    },
    [applyAutomationRoute, openPage, publishWidgets, pushToast, refreshCoreData, t],
  );

  const handleAutomationUri = useCallback(
    async (
      uri: string,
      options?: { fromBroadcast?: boolean },
    ): Promise<AndroidAutomationRunResult> => {
      const fromBroadcast = Boolean(options?.fromBroadcast);
      const parsed = parseIncomingBrulionUri(uri);
      if (!parsed) {
        return { ok: false, action: '', error: 'not_brulion', keyed: false };
      }
      const hasKeyParam = Boolean((parsed.searchParams.get('key') ?? '').trim());

      if (parsed.action === 'pair') {
        const status = await automationUriStatus().catch(() => null);
        if (status?.policy === 'off') {
          return {
            ok: false,
            action: 'pair',
            error: 'links_off',
            message: 'Refused by policy (links_off)',
            keyed: false,
          };
        }
        const offer = extractPairOfferFromUri(parsed);
        if (hasKeyParam || offer?.host) {
          const checkParams: Array<[string, string]> = [
            ['url', offer?.host || 'https://localhost'],
            ...(offer?.code ? [['code', offer.code] as [string, string]] : []),
            ...(hasKeyParam
              ? [['key', (parsed.searchParams.get('key') ?? '').trim()] as [string, string]]
              : []),
          ];
          const checkRes = await automationUriExecute(
            `brulion://pair${serializeQueryEntries(checkParams)}`,
            false,
          ).catch(() => null);
          if (checkRes && !checkRes.ok && checkRes.message.startsWith('Refused by policy')) {
            const errCode = extractAutomationErrorCode(checkRes.message);
            if (!fromBroadcast && errCode !== 'links_off') {
              pushToast({
                id: `android-uri-pair-err-${Date.now()}`,
                message: checkRes.message,
                tone: 'warning',
              });
            }
            return {
              ok: false,
              action: 'pair',
              error: errCode,
              message: checkRes.message,
              keyed: false,
            };
          }
        }
        if (offer) {
          useAppStore.getState().setPendingPairOffer(offer);
        }
        await navigate({ destination: 'agents' });
        return { ok: true, action: 'pair', keyed: hasKeyParam };
      }

      const { execUri, canonicalAction } = normalizeUriForExecution(parsed);
      const shouldOpenAfterWrite = shouldOpenWrittenNote(canonicalAction, parsed.searchParams);

      let res: AutomationUriExecuteDto;
      try {
        res = await automationUriExecute(execUri, false);
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        if (!fromBroadcast) {
          pushToast({
            id: `android-uri-err-${Date.now()}`,
            message,
            tone: 'danger',
          });
        }
        return {
          ok: false,
          action: canonicalAction,
          error: 'failed',
          message,
          keyed: false,
        };
      }

      if (!res.ok) {
        const errorCode = extractAutomationErrorCode(res.message);
        if (errorCode === 'confirm_required') {
          if (fromBroadcast) {
            return {
              ok: false,
              action: res.action || canonicalAction,
              error: 'key_required',
              message: 'Refused by policy (key_required)',
              keyed: false,
            };
          }
          const preview = await automationUriPreview(execUri).catch(() => null);
          if (!preview || !preview.ok || preview.verdict === 'refuse') {
            const errMsg = preview?.error || res.message;
            if (preview?.error !== 'links_off') {
              pushToast({
                id: `android-uri-preview-err-${Date.now()}`,
                message: errMsg,
                tone: 'warning',
              });
            }
            return {
              ok: false,
              action: preview?.action || res.action || canonicalAction,
              error: preview?.error || 'refused',
              message: errMsg,
              keyed: false,
            };
          }
          setUriConfirmError(null);
          setPendingUriConfirm({
            execUri,
            canonicalAction: preview.action || res.action || canonicalAction,
            shouldOpenAfterWrite,
            hasKeyParam,
            preview,
          });
          return {
            ok: false,
            action: preview.action || res.action || canonicalAction,
            error: 'confirm_required',
            message: res.message,
            keyed: false,
          };
        }

        if (!fromBroadcast && errorCode !== 'links_off') {
          pushToast({
            id: `android-uri-refused-${Date.now()}`,
            message: res.message,
            tone: 'warning',
          });
        }
        return {
          ok: false,
          action: res.action || canonicalAction,
          error: errorCode,
          message: res.message,
          keyed: false,
        };
      }

      return completeExecutedAutomationUri(
        res,
        canonicalAction,
        shouldOpenAfterWrite,
        hasKeyParam,
        fromBroadcast,
      );
    },
    [completeExecutedAutomationUri, navigate, pushToast],
  );

  useEffect(() => {
    if (!isAndroid || lockStatus.locked) return;
    const win = window as Window & {
      __BRULION_RUN_AUTOMATION_URI__?: (
        uri: string,
        fromBroadcast?: boolean,
      ) => Promise<AndroidAutomationRunResult>;
    };
    win.__BRULION_RUN_AUTOMATION_URI__ = (uri: string, fromBroadcast = true) =>
      handleAutomationUri(uri, { fromBroadcast });
    return () => {
      delete win.__BRULION_RUN_AUTOMATION_URI__;
    };
  }, [isAndroid, lockStatus.locked, handleAutomationUri]);

  useEffect(() => {
    if (!isAndroid || lockStatus.locked) return;
    void takeAndroidAutomationUri().then((uri) => {
      if (uri) void handleAutomationUri(uri);
    });
    return subscribeAndroidAutomationUri((uri) => {
      void handleAutomationUri(uri);
    });
  }, [isAndroid, lockStatus.locked, handleAutomationUri]);

  if (!isAndroid || lockStatus.locked) {
    return null;
  }

  const headShare = shareQueue[0] ?? null;
  const activeShare =
    headShare && (!settings?.androidShareImmediate || failedImmediateShare === headShare)
      ? headShare
      : null;
  const todayLabel = new Date().toLocaleDateString(undefined, {
    weekday: 'long',
    month: 'long',
    day: 'numeric',
  });

  if (activeShare) {
    const activeSkipped = (activeShare.files ?? []).filter((f) => Boolean(f.error));
    return (
      <AndroidShareSheet
        mode="review"
        payload={activeShare}
        queueIndex={1}
        queueTotal={shareQueue.length}
        defaultTarget={settings?.androidShareTargetMode === 'newNote' ? 'newNote' : 'journal'}
        todayLabel={todayLabel}
        currentPageTitle={activePage?.title ?? null}
        saving={shareSaving}
        error={shareError}
        onSave={async (req) => {
          setShareSaving(true);
          setShareError(null);
          const result = await saveShareRequest(req);
          setShareSaving(false);
          if (result.ok) {
            setFailedImmediateShare((prev) => (prev === activeShare ? null : prev));
            setShareQueue((prev) => prev.filter((item) => item !== activeShare));
          } else {
            setShareError(formatShareErrorWithSkipped(result.error, activeSkipped));
          }
        }}
        onClose={() => {
          setShareError(null);
          setFailedImmediateShare((prev) => (prev === activeShare ? null : prev));
          setShareQueue((prev) => prev.filter((item) => item !== activeShare));
        }}
      />
    );
  }

  if (summaryOpen && summaryItems.length > 0) {
    return (
      <AndroidShareSheet
        mode="summary"
        todayLabel={todayLabel}
        summaryItems={summaryItems}
        onSave={() => {}}
        onRetryFailed={() => drainWidgetInbox({ fromSheet: true })}
        onClose={() => {
          for (const id of shownFailedIdsRef.current) dismissedFailedIdsRef.current.add(id);
          closeInboxSummary();
        }}
      />
    );
  }

  if (pendingUriConfirm) {
    return (
      <Modal
        open
        ariaLabel={t('uriLinkCardTitle')}
        onClose={() => {
          if (uriConfirmBusy) return;
          setUriConfirmError(null);
          setPendingUriConfirm(null);
        }}
      >
        <div className="m9b-plan" data-testid="android-uri-confirm-modal">
          <div className="m9b-plan__text">
            <div>
              <strong>{pendingUriConfirm.preview.action}</strong> →{' '}
              <code>{pendingUriConfirm.preview.targetPath || t('planTargetFallback')}</code>
            </div>
            {pendingUriConfirm.preview.previewText ? (
              <div className="m9b-plan__quote">{pendingUriConfirm.preview.previewText}</div>
            ) : null}
            {uriConfirmError ? (
              <div className="sp-inline-error" data-testid="android-uri-confirm-error">
                {uriConfirmError}
              </div>
            ) : null}
          </div>
          <div className="m9b-actions">
            <Button
              variant="ghost"
              size="sm"
              disabled={uriConfirmBusy}
              onClick={() => {
                setUriConfirmError(null);
                setPendingUriConfirm(null);
              }}
              data-testid="android-uri-confirm-cancel"
            >
              {t('commonCancel')}
            </Button>
            <Button
              variant="primary"
              size="sm"
              loading={uriConfirmBusy}
              onClick={() => {
                const current = pendingUriConfirm;
                if (!current || uriConfirmBusy) return;
                setUriConfirmBusy(true);
                setUriConfirmError(null);
                void automationUriExecute(current.execUri, true)
                  .then(async (res) => {
                    if (!res.ok) {
                      setUriConfirmError(res.message);
                      return;
                    }
                    setPendingUriConfirm(null);
                    await completeExecutedAutomationUri(
                      res,
                      current.canonicalAction,
                      current.shouldOpenAfterWrite,
                      current.hasKeyParam,
                      false,
                    );
                  })
                  .catch((err) => {
                    setUriConfirmError(err instanceof Error ? err.message : String(err));
                  })
                  .finally(() => {
                    if (mountedRef.current) {
                      setUriConfirmBusy(false);
                    }
                  });
              }}
              data-testid="android-uri-confirm-accept"
            >
              {t('uriLinkPlanConfirm')}
            </Button>
          </div>
        </div>
      </Modal>
    );
  }

  return null;
}
