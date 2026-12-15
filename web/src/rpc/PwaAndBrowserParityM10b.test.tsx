import { readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  __resetPwaRuntimeForTests,
  automationRulesDelete,
  automationRulesDispatchEvent,
  automationRulesList,
  automationRulesSave,
  caldavTestConnection,
  createMockTransport,
  dismissPwaBanner,
  getPwaState,
  getSyncConfig,
  githubTestConnection,
  initPwaRuntime,
  ioListCapabilities,
  pdfAddAnnotation,
  pdfInspect,
  promptPwaInstall,
  registerActiveBrowserClient,
  saveSyncConfig,
  semanticSearch,
  semanticStatus,
  sendNativeAiMessage,
  sendWebNotification,
  setWebNotificationsEnabled,
} from '@/rpc';
import {
  browserImportTextFiles,
  browserListIoCapabilities,
  browserPdfAddAnnotation,
  browserPdfInspect,
  browserPublishStaticSite,
  browserRunExport,
  browserRunWebdavSync,
  browserSemanticSearch,
  browserSendAiMessage,
  browserTestCaldavConnection,
  browserTestGithubConnection,
  browserTestSyncConnection,
  saveBrowserAiConfig,
  saveBrowserSyncConfig,
  sealBrl1Browser,
} from '@/rpc/browserParity';
import { BrowserPwaSettingsCard } from '@/shell/BrowserPwaSettingsCard';
import { ShellPwaBanner } from '@/shell/ShellPwaBanner';
import { StatusBar } from '@/shell/StatusBar';
import { useAppStore } from '@/store/appStore';

const WEB_ROOT = resolve(__dirname, '../..');

function installFakeWasmBridge(): () => void {
  const win = window as unknown as Record<string, unknown>;
  const prev = win.__BRULION_WASM__;
  win.__BRULION_WASM__ = { dispatch: () => '{}' };
  return () => {
    if (prev === undefined) {
      delete win.__BRULION_WASM__;
    } else {
      win.__BRULION_WASM__ = prev;
    }
  };
}

describe('Milestone 10B: PWA Assets, Runtime, Browser Feature Parity & UI', () => {
  beforeEach(() => {
    localStorage.clear();
    sessionStorage.clear();
    __resetPwaRuntimeForTests();
    registerActiveBrowserClient(null);
    useAppStore.setState({ focusMode: false, activeTimers: [] });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    registerActiveBrowserClient(null);
    delete (window as unknown as Record<string, unknown>).__BRULION_WASM__;
  });

  it('ships valid PWA manifest.webmanifest, offline sw.js, PNG icons, and index.html links', () => {
    const manifestPath = resolve(WEB_ROOT, 'public/manifest.webmanifest');
    const swPath = resolve(WEB_ROOT, 'public/sw.js');
    const htmlPath = resolve(WEB_ROOT, 'index.html');

    expect(existsSync(manifestPath)).toBe(true);
    expect(existsSync(swPath)).toBe(true);
    expect(existsSync(resolve(WEB_ROOT, 'public/icons/icon-192.png'))).toBe(true);
    expect(existsSync(resolve(WEB_ROOT, 'public/icons/icon-512.png'))).toBe(true);
    expect(existsSync(resolve(WEB_ROOT, 'public/icons/icon-maskable-512.png'))).toBe(true);
    expect(existsSync(resolve(WEB_ROOT, 'public/icons/apple-touch-icon.png'))).toBe(true);

    const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as {
      name: string;
      display: string;
      icons: Array<{ src: string; sizes: string; purpose?: string }>;
      shortcuts: Array<{ name: string; url: string }>;
      share_target?: { action: string };
    };
    expect(manifest.name).toBe('Brulion');
    expect(manifest.display).toBe('standalone');
    expect(manifest.icons.some((i) => i.sizes === '192x192')).toBe(true);
    expect(manifest.icons.some((i) => i.sizes === '512x512' && i.purpose === 'maskable')).toBe(true);
    expect(manifest.shortcuts.length).toBeGreaterThanOrEqual(2);
    expect(manifest.share_target?.action).toBeTruthy();

    const sw = readFileSync(swPath, 'utf8');
    expect(sw).toContain('brulion-pwa-v');
    expect(sw).toContain('SKIP_WAITING');
    expect(sw).toContain('CLEAR_CACHES');
    expect(sw).toContain('notificationclick');
    expect(sw).toContain('wasm/brulion_wasm_bg.wasm');

    const html = readFileSync(htmlPath, 'utf8');
    expect(html).toContain('rel="manifest"');
    expect(html).toContain('manifest.webmanifest');
    expect(html).toContain('apple-touch-icon');
  });

  it('handles beforeinstallprompt, promptPwaInstall, session vs persistent dismiss, and online/offline events', async () => {
    const cleanup = initPwaRuntime();
    try {
      const promptSpy = vi.fn().mockResolvedValue(undefined);
      const ev = new Event('beforeinstallprompt') as Event & {
        prompt: () => Promise<void>;
        userChoice: Promise<{ outcome: 'accepted' | 'dismissed'; platform: string }>;
      };
      ev.prompt = promptSpy;
      ev.userChoice = Promise.resolve({ outcome: 'accepted', platform: 'web' });
      window.dispatchEvent(ev);

      expect(getPwaState().canInstall).toBe(true);

      // Update dismiss is session-only (does not touch localStorage)
      dismissPwaBanner('update');
      expect(getPwaState().dismissedUpdate).toBe(true);
      expect(localStorage.getItem('brulion:pwa-install-dismissed')).toBeNull();

      // Install dismiss persists to localStorage
      dismissPwaBanner('install');
      expect(getPwaState().dismissedInstall).toBe(true);
      expect(localStorage.getItem('brulion:pwa-install-dismissed')).toBe('1');

      const outcome = await promptPwaInstall();
      expect(promptSpy).toHaveBeenCalledTimes(1);
      expect(outcome).toBe('accepted');
      expect(getPwaState().installed).toBe(true);
      expect(getPwaState().canInstall).toBe(false);

      window.dispatchEvent(new Event('offline'));
      expect(getPwaState().offline).toBe(true);
      window.dispatchEvent(new Event('online'));
      expect(getPwaState().offline).toBe(false);
    } finally {
      cleanup();
    }
  });

  it('delivers browser Web Notifications when granted (wasmnotifiersink parity)', async () => {
    const ctorSpy = vi.fn();
    class FakeNotification {
      static permission: NotificationPermission = 'granted';
      static requestPermission = vi.fn().mockResolvedValue('granted');
      onclick: (() => void) | null = null;
      constructor(title: string, opts?: NotificationOptions) {
        ctorSpy(title, opts);
      }
      close() {}
    }
    const prevNotif = globalThis.Notification;
    (globalThis as unknown as Record<string, unknown>).Notification = FakeNotification;
    try {
      setWebNotificationsEnabled(true);
      const ok = await sendWebNotification({
        title: 'Standup reminder',
        body: 'In 5 minutes',
        tag: 'rem-1',
      });
      expect(ok).toBe(true);
      expect(ctorSpy).toHaveBeenCalledWith(
        'Standup reminder',
        expect.objectContaining({ body: 'In 5 minutes', tag: 'rem-1' }),
      );
    } finally {
      (globalThis as unknown as Record<string, unknown>).Notification = prevNotif;
    }
  });

  it('runs browser WebDAV sync with PROPFIND/PUT/GET and surfaces helpful CORS error diagnostics', async () => {
    const client = new BrulionClient(createMockTransport());
    registerActiveBrowserClient(client);

    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (init?.method === 'PROPFIND') {
        return new Response(
          '<d:multistatus><d:response><d:href>/Brulion/RemoteOnly.md</d:href></d:response></d:multistatus>',
          { status: 207 },
        );
      }
      if (init?.method === 'PUT') {
        return new Response('', { status: 201 });
      }
      if (url.endsWith('RemoteOnly.md')) {
        return new Response('# Remote note\n- From server', { status: 200 });
      }
      return new Response('', { status: 200 });
    });

    saveBrowserSyncConfig({
      provider: 'webdav',
      serverUrl: 'https://dav.example.com',
      remoteFolder: 'Brulion',
      username: 'alice',
      password: 'secret',
      localFolder: '',
      e2eEnabled: false,
      syncIntervalMinutes: 15,
    });

    const testRes = await browserTestSyncConnection();
    expect(testRes.ok).toBe(true);
    expect(testRes.resolvedUrl).toBe('https://dav.example.com/Brulion');

    const runRes = await browserRunWebdavSync(client);
    expect(runRes.ok).toBe(true);
    expect(runRes.state).toBe('synced');
    expect(runRes.uploaded).toBeGreaterThan(0);
    // The mock notebook's page ids are not vault paths, so it cannot hold `RemoteOnly.md` at that
    // exact path: the sync reports it instead of creating it somewhere else
    // (browserWebdavSync.test.ts covers downloads into a path-based notebook).
    expect(runRes.downloaded).toBe(0);
    expect(runRes.skippedPaths).toContain('RemoteOnly.md');
    expect(fetchSpy).toHaveBeenCalled();

    // CORS network error produces actionable CORS guidance
    fetchSpy.mockRejectedValueOnce(new TypeError('Failed to fetch'));
    const corsRes = await browserTestSyncConnection();
    expect(corsRes.ok).toBe(false);
    expect(corsRes.message).toMatch(/CORS/i);
  });

  it('sends browser AI chat to OpenAI-compatible and Anthropic (with direct-browser-access header)', async () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('anthropic.com')) {
        const hdrs = init?.headers as Record<string, string>;
        expect(hdrs['anthropic-dangerous-direct-browser-access']).toBe('true');
        return new Response(
          JSON.stringify({
            model: 'claude-sonnet-4-5',
            content: [{ text: 'Hello from Anthropic' }],
            usage: { input_tokens: 12, output_tokens: 5 },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        );
      }
      return new Response(
        JSON.stringify({
          model: 'qwen2.5:7b',
          choices: [{ message: { content: 'Hello from Ollama' } }],
          usage: { prompt_tokens: 8, completion_tokens: 4 },
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    });

    saveBrowserAiConfig({
      provider: 'anthropic',
      baseUrl: 'https://api.anthropic.com',
      model: 'claude-sonnet-4-5',
      apiKey: 'sk-ant-test',
      systemPrompt: 'Be concise.',
    });
    const ant = await browserSendAiMessage({ messages: [{ role: 'user', text: 'Hi' }] });
    expect(ant.ok).toBe(true);
    expect(ant.text).toBe('Hello from Anthropic');
    expect(ant.inputTokens).toBe(12);

    saveBrowserAiConfig({
      provider: 'openai',
      baseUrl: 'http://localhost:11434/v1',
      model: 'qwen2.5:7b',
      apiKey: '',
      systemPrompt: '',
    });
    const oai = await browserSendAiMessage({ messages: [{ role: 'user', text: 'Hi' }] });
    expect(oai.ok).toBe(true);
    expect(oai.text).toBe('Hello from Ollama');
    expect(fetchSpy).toHaveBeenCalledTimes(2);
  });

  it('tests browser GitHub & CalDAV connectivity, imports/exports, seals BRL1 with Web Crypto, searches, runs automations & annotates PDFs', async () => {
    const client = new BrulionClient(createMockTransport());
    registerActiveBrowserClient(client);

    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('api.github.com/repos/')) {
        return new Response(
          JSON.stringify({ full_name: 'janusz-bit/brulion', default_branch: 'main' }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        );
      }
      return new Response('', { status: 207 });
    });

    const gh = await browserTestGithubConnection({
      hostKind: 'github',
      apiBaseUrl: 'https://api.github.com',
      owner: 'janusz-bit',
      repo: 'brulion',
      branch: 'main',
      subdir: '',
    });
    expect(gh.ok).toBe(true);
    expect(gh.defaultBranch).toBe('main');

    const cal = await browserTestCaldavConnection({
      enabled: true,
      serverUrl: 'https://cal.example.com/dav/',
      username: 'alice',
      password: 'pw',
      calendarUrl: '',
      taskListUrl: '',
      icsFeedUrls: [],
      syncTasksBidirectional: true,
    });
    expect(cal.ok).toBe(true);
    expect(cal.calendars).toHaveLength(1);

    // Import + Export + BRL1 Web Crypto publishing
    const caps = browserListIoCapabilities();
    expect(caps.importers.length).toBeGreaterThanOrEqual(3);
    expect(caps.exporters.length).toBeGreaterThanOrEqual(2);

    const imp = await browserImportTextFiles(
      [{ name: 'QuantumNotes.md', content: '# Quantum Computing\nQubits and entanglement basics.' }],
      client,
    );
    expect(imp.importedPages).toBe(1);

    const exp = await browserRunExport(
      { exporterId: 'markdown-json', destinationPath: 'out.json' },
      client,
    );
    expect(exp.filesWritten).toBeGreaterThan(0);
    expect(exp.totalBytes).toBeGreaterThan(0);

    const sealed = await sealBrl1Browser('<h1>Secret Vault</h1>', 'hunter2-passphrase');
    const decoded = atob(sealed);
    expect(decoded.slice(0, 4)).toBe('BRL1');

    const pub = await browserPublishStaticSite(
      {
        destinationDir: '',
        scope: 'vault',
        siteTitle: 'My Web Vault',
        includeAttachments: false,
        password: 'secret-password',
      },
      client,
    );
    expect(pub.protected).toBe(true);
    expect(pub.filesWritten).toBe(1);

    // Hybrid TF-IDF + trigram semantic search finds imported note
    const sem = await browserSemanticSearch('quantum entanglement', 5, client);
    expect(sem.indexedChunks).toBeGreaterThan(0);
    expect(sem.hits.some((h) => h.title === 'QuantumNotes')).toBe(true);

    // Browser PDF inspect + persistent annotations
    const fakePdf = new TextEncoder().encode('%PDF-1.7\n/Title (Chapter 1 Intro)\n/Title (Chapter 2 Methods)');
    const inspected = browserPdfInspect('docs/paper.pdf', fakePdf);
    expect(inspected.outline.map((o) => o.title)).toEqual(['Chapter 1 Intro', 'Chapter 2 Methods']);
    const added = browserPdfAddAnnotation({
      relativePath: 'docs/paper.pdf',
      page: 2,
      text: 'Key equation',
      author: 'Janusz',
    });
    expect(added.ok).toBe(true);
    expect(added.annotationsCount).toBe(1);
    expect(browserPdfInspect('docs/paper.pdf').annotations).toHaveLength(1);
  });

  it('routes nativeBridge functions to browserParity automatically when WASM runtime is active', async () => {
    const restoreWasm = installFakeWasmBridge();
    const client = new BrulionClient(createMockTransport());
    registerActiveBrowserClient(client);

    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('api.github.com')) {
        return new Response(JSON.stringify({ full_name: 'a/b', default_branch: 'main' }), {
          status: 200,
        });
      }
      if (url.includes('cal.example')) {
        return new Response('', { status: 207 });
      }
      return new Response(
        JSON.stringify({ model: 'gpt-4o-mini', choices: [{ message: { content: 'WASM AI OK' } }] }),
        { status: 200 },
      );
    });

    try {
      await saveSyncConfig({
        provider: 'webdav',
        serverUrl: 'https://dav.wasm.test',
        remoteFolder: 'Vault',
        username: 'u',
        password: 'p',
        localFolder: '',
        e2eEnabled: false,
        syncIntervalMinutes: 0,
      });
      expect((await getSyncConfig()).serverUrl).toBe('https://dav.wasm.test');

      saveBrowserAiConfig({
        provider: 'openai',
        baseUrl: 'https://api.openai.com/v1',
        model: 'gpt-4o-mini',
        apiKey: 'sk-test',
        systemPrompt: '',
      });
      const aiRes = await sendNativeAiMessage({ messages: [{ role: 'user', text: 'Ping' }] });
      expect(aiRes.ok).toBe(true);
      expect(aiRes.text).toBe('WASM AI OK');

      const caps = await ioListCapabilities();
      expect(caps.importers.length).toBeGreaterThan(0);

      expect(
        (
          await githubTestConnection({
            hostKind: 'github',
            apiBaseUrl: 'https://api.github.com',
            owner: 'a',
            repo: 'b',
            branch: 'main',
            subdir: '',
          })
        ).ok,
      ).toBe(true);

      expect(
        (
          await caldavTestConnection({
            enabled: true,
            serverUrl: 'https://cal.example/dav',
            username: 'u',
            password: 'p',
            calendarUrl: '',
            taskListUrl: '',
            icsFeedUrls: [],
            syncTasksBidirectional: false,
          })
        ).ok,
      ).toBe(true);

      const st = await semanticStatus();
      expect(st.available).toBe(true);
      const sr = await semanticSearch('welcome');
      expect(sr.indexedChunks).toBeGreaterThan(0);

      const savedRule = await automationRulesSave({
        name: 'Inbox watcher',
        enabled: true,
        trigger: 'note_created',
        action: 'notify',
        actionPayload: 'New note!',
      });
      expect((await automationRulesList()).rules.some((r) => r.id === savedRule.id)).toBe(true);
      const fired = await automationRulesDispatchEvent({ trigger: 'note_created', pagePath: 'a.md' });
      expect(fired).toHaveLength(1);
      expect(fired[0]!.ok).toBe(true);
      expect((await automationRulesDelete(savedRule.id)).ok).toBe(true);

      expect((await pdfAddAnnotation({ relativePath: 'x.pdf', page: 1, text: 'Note' })).ok).toBe(true);
      expect((await pdfInspect('x.pdf'))?.annotations).toHaveLength(1);
    } finally {
      restoreWasm();
    }
  });

  it('renders ShellPwaBanner with update > install priority, compact rules, and actions', () => {
    const onReload = vi.fn();
    const onInstall = vi.fn();
    const onDismiss = vi.fn();

    // Update wins over install
    const { rerender } = render(
      <ShellPwaBanner
        browserRuntime
        updateWaiting
        installAvailable
        onReload={onReload}
        onInstall={onInstall}
        onDismiss={onDismiss}
      />,
    );
    const banner = screen.getByTestId('shell-pwa-banner');
    expect(banner).toHaveAttribute('data-variant', 'update');
    fireEvent.click(screen.getByTestId('shell-pwa-reload-btn'));
    expect(onReload).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId('shell-pwa-later-btn'));
    expect(onDismiss).toHaveBeenCalledWith('update');

    // Install variant when updateWaiting is false
    rerender(
      <ShellPwaBanner
        browserRuntime
        updateWaiting={false}
        installAvailable
        onReload={onReload}
        onInstall={onInstall}
        onDismiss={onDismiss}
      />,
    );
    expect(screen.getByTestId('shell-pwa-banner')).toHaveAttribute('data-variant', 'install');
    fireEvent.click(screen.getByTestId('shell-pwa-install-btn'));
    expect(onInstall).toHaveBeenCalledTimes(1);

    // Hidden when browserRuntime is false
    rerender(
      <ShellPwaBanner
        browserRuntime={false}
        updateWaiting
        installAvailable
        onReload={onReload}
        onInstall={onInstall}
        onDismiss={onDismiss}
      />,
    );
    expect(screen.queryByTestId('shell-pwa-banner')).toBeNull();
  });

  it('renders StatusBar PWA pill with priority update > offline > cached only in WASM runtime', () => {
    const restoreWasm = installFakeWasmBridge();
    try {
      __resetPwaRuntimeForTests({ cacheReady: true, offline: false, updateWaiting: false });
      const { rerender } = render(<StatusBar />);
      expect(screen.getByTestId('statusbar-pwa-pill')).toHaveAttribute('data-state', 'cached');

      act(() => {
        __resetPwaRuntimeForTests({ cacheReady: true, offline: true, updateWaiting: false });
      });
      rerender(<StatusBar />);
      expect(screen.getByTestId('statusbar-pwa-pill')).toHaveAttribute('data-state', 'offline');

      act(() => {
        __resetPwaRuntimeForTests({ cacheReady: true, offline: true, updateWaiting: true });
      });
      rerender(<StatusBar />);
      expect(screen.getByTestId('statusbar-pwa-pill')).toHaveAttribute('data-state', 'update');
    } finally {
      restoreWasm();
    }
  });

  it('renders BrowserPwaSettingsCard groups, capability matrix, CORS guidance, and controls', async () => {
    const onInstall = vi.fn();
    const onCheckUpdate = vi.fn();
    const onReload = vi.fn();
    const onRefreshCache = vi.fn();
    const onToggleNotifications = vi.fn();
    const onSendTest = vi.fn();
    const onCopyCorsHeaders = vi.fn();

    render(
      <BrowserPwaSettingsCard
        state={{
          displayMode: 'browser',
          cache: 'ready',
          updateWaiting: false,
          online: true,
          version: '0.43.0',
          cachedAt: '09:42',
          cacheSize: '18.4 MB',
          installAvailable: true,
        }}
        notifications={{ permission: 'granted', enabled: true }}
        origin="https://notes.example.org"
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        onInstall={onInstall}
        onCheckUpdate={onCheckUpdate}
        onReload={onReload}
        onRefreshCache={onRefreshCache}
        onToggleNotifications={onToggleNotifications}
        onSendTest={onSendTest}
        onCopyCorsHeaders={onCopyCorsHeaders}
      />,
    );

    expect(screen.getByTestId('settings-system-pwa')).toBeInTheDocument();
    expect(screen.getByTestId('settings-pwa-badge-mode')).toBeInTheDocument();
    expect(screen.getByTestId('settings-pwa-badge-cache')).toBeInTheDocument();
    expect(screen.getByTestId('pwa-caps-browser')).toBeInTheDocument();
    expect(screen.getByTestId('pwa-caps-native')).toBeInTheDocument();
    expect(screen.getByTestId('pwa-cap-webdav')).toBeInTheDocument();
    expect(screen.getByTestId('pwa-cap-terminal')).toBeInTheDocument();
    expect(screen.getByTestId('pwa-cors-origin')).toHaveTextContent('https://notes.example.org');

    fireEvent.click(screen.getByTestId('settings-pwa-install-btn'));
    expect(onInstall).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId('settings-pwa-check-update-btn'));
    expect(onCheckUpdate).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId('settings-pwa-refresh-cache-btn'));
    expect(onRefreshCache).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId('settings-pwa-notif-switch'));
    expect(onToggleNotifications).toHaveBeenCalledWith(false);
    fireEvent.click(screen.getByTestId('settings-pwa-notif-test-btn'));
    expect(onSendTest).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId('pwa-cors-copy-btn'));
    await waitFor(() => {
      expect(onCopyCorsHeaders).toHaveBeenCalledWith(
        expect.stringContaining('Access-Control-Allow-Origin: https://notes.example.org'),
      );
    });
  });
});
