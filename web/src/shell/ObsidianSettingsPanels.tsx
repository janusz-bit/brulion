import { Keyboard, Layout, Paintbrush, Plus, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { Badge, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { CssSnippetDto, HotkeyBindingDto, WorkspaceLayoutDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';

const STORAGE_READABLE = 'brulion.readableLineLength';
const STORAGE_STRICT_BREAKS = 'brulion.strictLineBreaks';
const STORAGE_FONT_SCALE = 'brulion.fontScale';
const STORAGE_FONT_READING = 'brulion.fontReading';
const STORAGE_FONT_UI = 'brulion.fontUi';
const STORAGE_FONT_MONO = 'brulion.fontMono';

export function applyStoredTypographyPreferences(): void {
  if (typeof document === 'undefined' || typeof window === 'undefined') return;
  try {
    const root = document.documentElement;
    const readable = window.localStorage.getItem(STORAGE_READABLE) !== 'false';
    root.dataset.readableLineLength = readable ? 'true' : 'false';

    const strictBreaks = window.localStorage.getItem(STORAGE_STRICT_BREAKS) === 'true';
    root.dataset.strictLineBreaks = strictBreaks ? 'true' : 'false';

    const scaleRaw = window.localStorage.getItem(STORAGE_FONT_SCALE);
    const scale = scaleRaw ? Number.parseFloat(scaleRaw) : 1;
    if (Number.isFinite(scale) && scale >= 0.8 && scale <= 1.4) {
      root.style.setProperty('--brulion-font-scale', String(scale));
    }

    const reading = window.localStorage.getItem(STORAGE_FONT_READING);
    if (reading) root.style.setProperty('--brulion-font-reading', reading);
    const ui = window.localStorage.getItem(STORAGE_FONT_UI);
    if (ui) root.style.setProperty('--brulion-font-ui', ui);
    const mono = window.localStorage.getItem(STORAGE_FONT_MONO);
    if (mono) root.style.setProperty('--brulion-font-mono', mono);
  } catch {
    // Ignore storage restriction errors in sandboxed iframes.
  }
}

export function ObsidianSettingsPanels() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const commands = useAppStore((s) => s.commands);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePageId = useAppStore((s) => s.activePageId);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const stackedTabs = useAppStore((s) => s.stackedTabs);
  const splitDirection = useAppStore((s) => s.splitDirection);
  const navigate = useAppStore((s) => s.navigate);
  const pushToast = useAppStore((s) => s.pushToast);

  // Typography & reading preferences
  const [readableLineLength, setReadableLineLength] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(STORAGE_READABLE) !== 'false';
    } catch {
      return true;
    }
  });
  const [strictLineBreaks, setStrictLineBreaks] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(STORAGE_STRICT_BREAKS) === 'true';
    } catch {
      return false;
    }
  });
  const [fontScale, setFontScale] = useState<number>(() => {
    try {
      const v = Number.parseFloat(window.localStorage.getItem(STORAGE_FONT_SCALE) ?? '1');
      return Number.isFinite(v) && v >= 0.8 && v <= 1.4 ? v : 1;
    } catch {
      return 1;
    }
  });
  const [fontReading, setFontReading] = useState<string>(() => {
    try {
      return window.localStorage.getItem(STORAGE_FONT_READING) ?? '';
    } catch {
      return '';
    }
  });
  const [fontUi, setFontUi] = useState<string>(() => {
    try {
      return window.localStorage.getItem(STORAGE_FONT_UI) ?? '';
    } catch {
      return '';
    }
  });
  const [fontMono, setFontMono] = useState<string>(() => {
    try {
      return window.localStorage.getItem(STORAGE_FONT_MONO) ?? '';
    } catch {
      return '';
    }
  });

  // CSS Snippets state
  const [snippets, setSnippets] = useState<CssSnippetDto[]>([]);
  const [newSnippetName, setNewSnippetName] = useState('');
  const [newSnippetCss, setNewSnippetCss] = useState('');
  const [creatingSnippet, setCreatingSnippet] = useState(false);

  // Hotkeys state
  const [hotkeys, setHotkeys] = useState<HotkeyBindingDto[]>([]);
  const [capturingCmdId, setCapturingCmdId] = useState<string | null>(null);

  // Workspaces state
  const [workspaces, setWorkspaces] = useState<WorkspaceLayoutDto[]>([]);
  const [workspaceName, setWorkspaceName] = useState('');

  const refreshAll = useCallback(async () => {
    if (!client) return;
    try {
      const [sn, hk, ws] = await Promise.all([
        client.call('snippets.list', {}),
        client.call('hotkeys.list', {}),
        client.call('workspaces.list', {}),
      ]);
      setSnippets(sn.snippets);
      setHotkeys(hk.bindings);
      setWorkspaces(ws.workspaces);
    } catch {
      // Ignore if transport doesn't support yet
    }
  }, [client]);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);

  const toggleReadable = () => {
    const next = !readableLineLength;
    setReadableLineLength(next);
    try {
      window.localStorage.setItem(STORAGE_READABLE, String(next));
    } catch {
      // ignore
    }
    document.documentElement.dataset.readableLineLength = next ? 'true' : 'false';
  };

  const toggleStrictBreaks = () => {
    const next = !strictLineBreaks;
    setStrictLineBreaks(next);
    try {
      window.localStorage.setItem(STORAGE_STRICT_BREAKS, String(next));
    } catch {
      // ignore
    }
    document.documentElement.dataset.strictLineBreaks = next ? 'true' : 'false';
  };

  const handleFontScale = (next: number) => {
    setFontScale(next);
    try {
      window.localStorage.setItem(STORAGE_FONT_SCALE, String(next));
    } catch {
      // ignore
    }
    document.documentElement.style.setProperty('--brulion-font-scale', String(next));
  };

  const handleCustomFont = (
    kind: 'reading' | 'ui' | 'mono',
    value: string,
  ) => {
    const cssVar =
      kind === 'reading'
        ? '--brulion-font-reading'
        : kind === 'ui'
          ? '--brulion-font-ui'
          : '--brulion-font-mono';
    const storageKey =
      kind === 'reading'
        ? STORAGE_FONT_READING
        : kind === 'ui'
          ? STORAGE_FONT_UI
          : STORAGE_FONT_MONO;
    if (kind === 'reading') setFontReading(value);
    else if (kind === 'ui') setFontUi(value);
    else setFontMono(value);
    try {
      if (value.trim()) {
        window.localStorage.setItem(storageKey, value.trim());
        document.documentElement.style.setProperty(cssVar, value.trim());
      } else {
        window.localStorage.removeItem(storageKey);
        document.documentElement.style.removeProperty(cssVar);
      }
    } catch {
      // ignore
    }
  };

  const handleSaveSnippet = async () => {
    if (!client) return;
    const name = newSnippetName.trim();
    if (!name) return;
    try {
      const res = await client.call('snippets.save', {
        name,
        css: newSnippetCss,
        enabled: true,
      });
      setSnippets(res.snippets);
      setNewSnippetName('');
      setNewSnippetCss('');
      setCreatingSnippet(false);
      window.dispatchEvent(new CustomEvent('brulion-snippets-changed'));
      pushToast({ id: `snip-${Date.now()}`, message: name, tone: 'success' });
    } catch (err) {
      pushToast({ id: `snip-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleToggleSnippet = async (name: string, enabled: boolean) => {
    if (!client) return;
    try {
      const res = await client.call('snippets.toggle', { name, enabled });
      setSnippets(res.snippets);
      window.dispatchEvent(new CustomEvent('brulion-snippets-changed'));
    } catch (err) {
      pushToast({ id: `snip-t-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleDeleteSnippet = async (name: string) => {
    if (!client) return;
    try {
      const res = await client.call('snippets.delete', { name });
      setSnippets(res.snippets);
      window.dispatchEvent(new CustomEvent('brulion-snippets-changed'));
    } catch (err) {
      pushToast({ id: `snip-d-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleSetHotkey = async (commandId: string, keys: string | null) => {
    if (!client) return;
    try {
      const res = await client.call('hotkeys.set', {
        commandId,
        keys: keys ?? undefined,
      });
      setHotkeys(res.bindings);
      setCapturingCmdId(null);
      window.dispatchEvent(new CustomEvent('brulion-hotkeys-changed'));
    } catch (err) {
      pushToast({ id: `hk-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleSaveWorkspace = async () => {
    if (!client) return;
    const name = workspaceName.trim();
    if (!name) return;
    const stateJson = JSON.stringify({
      activeDestination,
      activePageId,
      sidebarOpen,
      inspectorOpen,
      stackedTabs,
      splitDirection,
    });
    try {
      const res = await client.call('workspaces.save', { name, stateJson });
      setWorkspaces(res.workspaces);
      setWorkspaceName('');
      pushToast({ id: `ws-${Date.now()}`, message: name, tone: 'success' });
    } catch (err) {
      pushToast({ id: `ws-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleLoadWorkspace = async (ws: WorkspaceLayoutDto) => {
    try {
      const parsed = JSON.parse(ws.stateJson) as {
        activeDestination?: string;
        activePageId?: string | null;
        sidebarOpen?: boolean;
        inspectorOpen?: boolean;
        stackedTabs?: boolean;
        splitDirection?: 'vertical' | 'horizontal';
      };
      useAppStore.setState((prev) => ({
        sidebarOpen: parsed.sidebarOpen ?? prev.sidebarOpen,
        inspectorOpen: parsed.inspectorOpen ?? prev.inspectorOpen,
        stackedTabs: parsed.stackedTabs ?? prev.stackedTabs,
        splitDirection: parsed.splitDirection ?? prev.splitDirection,
      }));
      if (parsed.activePageId) {
        await navigate({ destination: 'page', pageId: parsed.activePageId });
      } else if (parsed.activeDestination) {
        await navigate({ destination: parsed.activeDestination as typeof activeDestination });
      }
      pushToast({ id: `ws-load-${Date.now()}`, message: ws.name, tone: 'success' });
    } catch (err) {
      pushToast({ id: `ws-l-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleDeleteWorkspace = async (name: string) => {
    if (!client) return;
    try {
      const res = await client.call('workspaces.save', { name, delete: true });
      setWorkspaces(res.workspaces);
    } catch (err) {
      pushToast({ id: `ws-d-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const hotkeyMap = new Map(hotkeys.map((b) => [b.commandId, b.keys]));

  return (
    <>
      <div className="sheet-divider" />

      {/* Readable Line Length, Strict Line Breaks, Font Scale & Custom Fonts */}
      <div className="sheet-row" data-testid="settings-readable-line-length-row">
        <div>
          <div className="settings-field-title">{t('settingsReadableLineLength')}</div>
        </div>
        <Button
          type="button"
          variant={readableLineLength ? 'primary' : 'secondary'}
          size="sm"
          aria-pressed={readableLineLength}
          data-testid="settings-readable-line-length-toggle"
          onClick={toggleReadable}
        >
          {readableLineLength ? 'ON' : 'OFF'}
        </Button>
      </div>

      <div className="sheet-row" data-testid="settings-strict-breaks-row">
        <div>
          <div className="settings-field-title">{t('settingsStrictLineBreaks')}</div>
        </div>
        <Button
          type="button"
          variant={strictLineBreaks ? 'primary' : 'secondary'}
          size="sm"
          aria-pressed={strictLineBreaks}
          data-testid="settings-strict-breaks-toggle"
          onClick={toggleStrictBreaks}
        >
          {strictLineBreaks ? 'ON' : 'OFF'}
        </Button>
      </div>

      <div className="sheet-row" data-testid="settings-font-scale-row">
        <div>
          <div className="settings-field-title">
            {t('settingsFontScale')} ({Math.round(fontScale * 100)}%)
          </div>
        </div>
        <input
          type="range"
          min={0.85}
          max={1.25}
          step={0.05}
          value={fontScale}
          aria-label={t('settingsFontScale')}
          data-testid="settings-font-scale-slider"
          onChange={(e) => handleFontScale(Number(e.target.value))}
        />
      </div>

      <div className="settings-block" data-testid="settings-custom-fonts-block">
        <div className="settings-field-title">{t('settingsCustomFonts')}</div>
        <div className="obsidian-settings-grid">
          <input
            type="text"
            className="b-field"
            placeholder="Reading font (e.g. Georgia, serif)"
            value={fontReading}
            onChange={(e) => handleCustomFont('reading', e.target.value)}
          />
          <input
            type="text"
            className="b-field"
            placeholder="UI font (e.g. Inter, sans-serif)"
            value={fontUi}
            onChange={(e) => handleCustomFont('ui', e.target.value)}
          />
          <input
            type="text"
            className="b-field"
            placeholder="Mono font (e.g. JetBrains Mono)"
            value={fontMono}
            onChange={(e) => handleCustomFont('mono', e.target.value)}
          />
        </div>
      </div>

      <div className="sheet-divider" />

      {/* CSS Snippets */}
      <div className="settings-block" data-testid="settings-snippets-panel">
        <div className="obsidian-settings-head">
          <div>
            <div className="settings-field-title">
              <Paintbrush size={14} aria-hidden="true" /> {t('snippetsTitle')}
            </div>
            <div className="settings-field-desc">{t('snippetsSubtitle')}</div>
          </div>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            icon={<Plus size={13} />}
            data-testid="snippets-new-btn"
            onClick={() => setCreatingSnippet((v) => !v)}
          >
            {t('snippetsNewBtn')}
          </Button>
        </div>

        {creatingSnippet ? (
          <div className="obsidian-snippet-editor">
            <input
              type="text"
              className="b-field"
              placeholder="my-snippet.css"
              data-testid="snippets-name-input"
              value={newSnippetName}
              onChange={(e) => setNewSnippetName(e.target.value)}
            />
            <textarea
              className="b-field obsidian-snippet-textarea"
              rows={4}
              placeholder=".reading-heading--h1 { letter-spacing: 0.02em; }"
              data-testid="snippets-css-input"
              value={newSnippetCss}
              onChange={(e) => setNewSnippetCss(e.target.value)}
            />
            <div className="obsidian-settings-actions">
              <Button variant="primary" size="sm" onClick={() => void handleSaveSnippet()}>
                {t('save')}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setCreatingSnippet(false)}>
                {t('close')}
              </Button>
            </div>
          </div>
        ) : null}

        <div className="obsidian-settings-list">
          {snippets.map((sn) => (
            <div key={sn.name} className="obsidian-settings-item">
              <div className="obsidian-settings-item__meta">
                <strong>{sn.name}</strong>
                <Badge>{sn.source}</Badge>
              </div>
              <div className="obsidian-settings-actions">
                <Button
                  type="button"
                  variant={sn.enabled ? 'primary' : 'secondary'}
                  size="sm"
                  aria-pressed={sn.enabled}
                  onClick={() => void handleToggleSnippet(sn.name, !sn.enabled)}
                >
                  {sn.enabled ? 'ON' : 'OFF'}
                </Button>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  aria-label={t('delete')}
                  icon={<Trash2 size={13} />}
                  onClick={() => void handleDeleteSnippet(sn.name)}
                />
              </div>
            </div>
          ))}
        </div>
      </div>

      <div className="sheet-divider" />

      {/* Custom Hotkeys */}
      <div className="settings-block" data-testid="settings-hotkeys-panel">
        <div className="settings-field-title">
          <Keyboard size={14} aria-hidden="true" /> {t('hotkeysTitle')}
        </div>
        <div className="settings-field-desc">{t('hotkeysSubtitle')}</div>
        <div className="obsidian-settings-list">
          {commands.slice(0, 12).map((cmd) => {
            const bound = hotkeyMap.get(cmd.id);
            const capturing = capturingCmdId === cmd.id;
            return (
              <div key={cmd.id} className="obsidian-settings-item">
                <span>{cmd.title}</span>
                <div className="obsidian-settings-actions">
                  {capturing ? (
                    <input
                      type="text"
                      className="b-field obsidian-hotkey-capture"
                      readOnly
                      autoFocus
                      placeholder="Press keys…"
                      onKeyDown={(e) => {
                        e.preventDefault();
                        if (e.key === 'Escape') {
                          setCapturingCmdId(null);
                          return;
                        }
                        if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
                        const parts: string[] = [];
                        if (e.ctrlKey || e.metaKey) parts.push('Ctrl');
                        if (e.altKey) parts.push('Alt');
                        if (e.shiftKey) parts.push('Shift');
                        parts.push(e.key.length === 1 ? e.key.toUpperCase() : e.key);
                        void handleSetHotkey(cmd.id, parts.join('+'));
                      }}
                      onBlur={() => setCapturingCmdId(null)}
                    />
                  ) : (
                    <Button
                      type="button"
                      variant={bound ? 'primary' : 'secondary'}
                      size="sm"
                      onClick={() => setCapturingCmdId(cmd.id)}
                    >
                      {bound ?? cmd.shortcut ?? '+'}
                    </Button>
                  )}
                  {bound ? (
                    <Button
                      type="button"
                      variant="icon"
                      size="sm"
                      aria-label={t('delete')}
                      icon={<Trash2 size={12} />}
                      onClick={() => void handleSetHotkey(cmd.id, null)}
                    />
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      <div className="sheet-divider" />

      {/* Workspaces */}
      <div className="settings-block" data-testid="settings-workspaces-panel">
        <div className="settings-field-title">
          <Layout size={14} aria-hidden="true" /> {t('workspacesTitle')}
        </div>
        <div className="obsidian-settings-inline">
          <input
            type="text"
            className="b-field"
            placeholder="e.g. Writing / Research"
            data-testid="workspaces-name-input"
            value={workspaceName}
            onChange={(e) => setWorkspaceName(e.target.value)}
          />
          <Button
            type="button"
            variant="primary"
            size="sm"
            disabled={!workspaceName.trim()}
            data-testid="workspaces-save-btn"
            onClick={() => void handleSaveWorkspace()}
          >
            {t('workspacesSaveCurrent')}
          </Button>
        </div>
        <div className="obsidian-settings-list">
          {workspaces.map((ws) => (
            <div key={ws.name} className="obsidian-settings-item">
              <span>{ws.name}</span>
              <div className="obsidian-settings-actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  onClick={() => void handleLoadWorkspace(ws)}
                >
                  {t('settingsOpenSectionBtn')}
                </Button>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  aria-label={t('delete')}
                  icon={<Trash2 size={12} />}
                  onClick={() => void handleDeleteWorkspace(ws.name)}
                />
              </div>
            </div>
          ))}
        </div>
      </div>
    </>
  );
}
