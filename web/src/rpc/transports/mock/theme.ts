import type {
  AccentName,
  AppSettingsSnapshot,
  BootstrapResult,
  NavigateTarget,
  OutlineStyle,
  RpcMethodName,
  UiLanguage,
} from '../../protocol';

/**
 * Exact Nocny 2 (dark) CSS custom properties matching
 * `rust/crates/brulion-app-ui/src/palette.rs::ThemeColors::css_variables()`.
 */
export const NOCNY2_CSS_VARS: Record<string, string> = {
  '--brulion-bg': '#000000',
  '--brulion-bg-rail': '#08080a',
  '--brulion-bg-pane': '#0e0e11',
  '--brulion-bg-sunken': '#141417',
  '--brulion-bg-elevated': '#1c1c20',
  '--brulion-bg-elevated2': '#26262b',
  '--brulion-border': '#26262b',
  '--brulion-border-subtle': '#1c1c20',
  '--brulion-border-strong': '#3a3a42',
  '--brulion-border-control': '#7a7a84',
  '--brulion-accent': '#ff7a66',
  '--brulion-accent-hover': '#ff8a78',
  '--brulion-accent-text': '#ff8a78',
  '--brulion-accent-solid': '#ff7a66',
  '--brulion-accent-on': '#1a0703',
  '--brulion-fg': '#ededf0',
  '--brulion-fg-muted': '#a9a9b1',
  '--brulion-fg-faint': '#94949c',
  '--brulion-link': '#86b7ff',
  '--brulion-link-hover': '#b3d0ff',
  '--brulion-link-missing': '#a9a9b1',
  '--brulion-tag-fg': '#b9a2ff',
  '--brulion-tag-bg': '#b9a2ff21',
  '--brulion-danger': '#ff5d7a',
  '--brulion-danger-hover': '#ff7a91',
  '--brulion-danger-fg': '#1a0307',
  '--brulion-danger-text': '#ff6e88',
  '--brulion-danger-bg': '#ff5d7a29',
  '--brulion-warning-text': '#f2b33d',
  '--brulion-warning-bg': '#f2b33d21',
  '--brulion-success': '#7fd1a8',
  '--brulion-success-text': '#7fd1a8',
  '--brulion-success-bg': '#7fd1a824',
  '--brulion-info': '#86b7ff',
  '--brulion-info-text': '#86b7ff',
  '--brulion-info-bg': '#86b7ff24',
  '--brulion-chip-due-fg': '#a9a9b1',
  '--brulion-chip-due-bg': '#1c1c20',
  '--brulion-chip-overdue-bg': '#ff5d7a29',
  '--brulion-chip-scheduled-fg': '#a9a9b1',
  '--brulion-chip-scheduled-bg': '#1c1c20',
  '--brulion-chip-reminder-fg': '#f2b33d',
  '--brulion-chip-reminder-bg': '#f2b33d21',
  '--brulion-chip-recurrence-fg': '#a9a9b1',
  '--brulion-chip-recurrence-bg': '#1c1c20',
  '--brulion-chip-done-fg': '#94949c',
  '--brulion-chip-done-bg': '#1c1c20',
  '--brulion-chip-neutral-bg': '#1c1c20',
  '--brulion-margin-tick-reminder': '#f2b33d',
  '--brulion-margin-tick-overdue': '#ff5d7a',
  '--brulion-margin-tick-agent': '#b9a2ff',
  '--brulion-margin-tick-conflict': '#86b7ff',
  '--brulion-margin-tick-edit': '#ff7a66',
  '--brulion-agent': '#b9a2ff',
  '--brulion-agent-bg': '#b9a2ff21',
  '--brulion-syntax-keyword': '#c3a6ff',
  '--brulion-syntax-type': '#6fd0dc',
  '--brulion-syntax-function': '#86b7ff',
  '--brulion-syntax-string': '#9bd8a9',
  '--brulion-syntax-number': '#f2b33d',
  '--brulion-syntax-meta': '#ff8ea1',
  '--brulion-bg-hover': '#ededf012',
  '--brulion-bg-pressed': '#ededf01f',
  '--brulion-bg-selected': '#ededf01a',
  '--brulion-bg-inverse': '#ededf0',
  '--brulion-fg-inverse': '#000000',
  '--brulion-primary': '#ededf0',
  '--brulion-primary-hover': '#ffffff',
  '--brulion-primary-pressed': '#d0d0d6',
  '--brulion-primary-fg': '#000000',
  '--brulion-selection': '#ff7a664d',
  '--brulion-focus-ring': '#9fc3e6',
  '--brulion-scrim-modal': '#080a1099',
  '--brulion-diff-add-bg': '#7fd1a821',
  '--brulion-diff-add-strong': '#7fd1a852',
  '--brulion-diff-del-bg': '#ff5d7a24',
  '--brulion-diff-del-strong': '#ff5d7a5c',
  '--brulion-scrollbar': '#ededf038',
  '--brulion-switch-thumb': '#ededf0',
  '--brulion-shadow': '#00000099',
};

/**
 * Exact Papier 2 (light) CSS custom properties matching
 * `rust/crates/brulion-app-ui/src/palette.rs::ThemeColors::css_variables()`.
 */
export const PAPIER2_CSS_VARS: Record<string, string> = {
  '--brulion-bg': '#fbfcfd',
  '--brulion-bg-rail': '#e9ecf0',
  '--brulion-bg-pane': '#f0f2f5',
  '--brulion-bg-sunken': '#f0f2f5',
  '--brulion-bg-elevated': '#ffffff',
  '--brulion-bg-elevated2': '#ffffff',
  '--brulion-border': '#d8dde4',
  '--brulion-border-subtle': '#e3e7ec',
  '--brulion-border-strong': '#c3c9d2',
  '--brulion-border-control': '#7b828d',
  '--brulion-accent': '#b8461c',
  '--brulion-accent-hover': '#a63f19',
  '--brulion-accent-text': '#a63f19',
  '--brulion-accent-solid': '#b8461c',
  '--brulion-accent-on': '#ffffff',
  '--brulion-fg': '#1f2430',
  '--brulion-fg-muted': '#4c5361',
  '--brulion-fg-faint': '#5b616e',
  '--brulion-link': '#2a5fc0',
  '--brulion-link-hover': '#1f4ea3',
  '--brulion-link-missing': '#4c5361',
  '--brulion-tag-fg': '#5f3fc9',
  '--brulion-tag-bg': '#5f3fc91a',
  '--brulion-danger': '#c01f43',
  '--brulion-danger-hover': '#a81a3a',
  '--brulion-danger-fg': '#ffffff',
  '--brulion-danger-text': '#c01f43',
  '--brulion-danger-bg': '#c01f431a',
  '--brulion-warning-text': '#7d5000',
  '--brulion-warning-bg': '#7d500024',
  '--brulion-success': '#1b7046',
  '--brulion-success-text': '#1b7046',
  '--brulion-success-bg': '#1b70461a',
  '--brulion-info': '#2a5fc0',
  '--brulion-info-text': '#2a5fc0',
  '--brulion-info-bg': '#2a5fc01f',
  '--brulion-chip-due-fg': '#4c5361',
  '--brulion-chip-due-bg': '#e3e7ec',
  '--brulion-chip-overdue-bg': '#c01f431a',
  '--brulion-chip-scheduled-fg': '#4c5361',
  '--brulion-chip-scheduled-bg': '#e3e7ec',
  '--brulion-chip-reminder-fg': '#7d5000',
  '--brulion-chip-reminder-bg': '#7d500024',
  '--brulion-chip-recurrence-fg': '#4c5361',
  '--brulion-chip-recurrence-bg': '#e3e7ec',
  '--brulion-chip-done-fg': '#5b616e',
  '--brulion-chip-done-bg': '#e3e7ec',
  '--brulion-chip-neutral-bg': '#e3e7ec',
  '--brulion-margin-tick-reminder': '#7d5000',
  '--brulion-margin-tick-overdue': '#c01f43',
  '--brulion-margin-tick-agent': '#5f3fc9',
  '--brulion-margin-tick-conflict': '#2a5fc0',
  '--brulion-margin-tick-edit': '#b8461c',
  '--brulion-agent': '#5f3fc9',
  '--brulion-agent-bg': '#5f3fc91a',
  '--brulion-syntax-keyword': '#6a3fd0',
  '--brulion-syntax-type': '#09626e',
  '--brulion-syntax-function': '#2556b0',
  '--brulion-syntax-string': '#17653f',
  '--brulion-syntax-number': '#7a4f00',
  '--brulion-syntax-meta': '#ad2340',
  '--brulion-bg-hover': '#1f24300d',
  '--brulion-bg-pressed': '#1f243017',
  '--brulion-bg-selected': '#1f243012',
  '--brulion-bg-inverse': '#1f2430',
  '--brulion-fg-inverse': '#fbfcfd',
  '--brulion-primary': '#1f2430',
  '--brulion-primary-hover': '#2d3445',
  '--brulion-primary-pressed': '#151923',
  '--brulion-primary-fg': '#fbfcfd',
  '--brulion-selection': '#b8461c33',
  '--brulion-focus-ring': '#2f6fd0',
  '--brulion-scrim-modal': '#cbd0d88a',
  '--brulion-diff-add-bg': '#1b704621',
  '--brulion-diff-add-strong': '#1b70464d',
  '--brulion-diff-del-bg': '#c01f431c',
  '--brulion-diff-del-strong': '#c01f4347',
  '--brulion-scrollbar': '#1f243038',
  '--brulion-switch-thumb': '#ffffff',
  '--brulion-shadow': '#1f243029',
};

const ACCENT_OVERRIDES: Record<
  Exclude<AccentName, 'custom'>,
  { dark: [string, string, string, string]; light: [string, string, string, string] }
> = {
  coral: {
    dark: ['#ff7a66', '#ff8a78', '#ff7a66', '#1a0703'],
    light: ['#b8461c', '#a63f19', '#b8461c', '#ffffff'],
  },
  red: {
    dark: ['#e2574c', '#ef7a6f', '#c4463a', '#ffffff'],
    light: ['#c4463a', '#ad3e2c', '#c4463a', '#ffffff'],
  },
  blue: {
    dark: ['#6ea8fe', '#8bc0ff', '#2c65b8', '#ffffff'],
    light: ['#2a5fc0', '#1f4ea3', '#2a5fc0', '#ffffff'],
  },
  green: {
    dark: ['#64c995', '#7fd1a8', '#1e784b', '#ffffff'],
    light: ['#1b7046', '#155c39', '#1b7046', '#ffffff'],
  },
  teal: {
    dark: ['#4ec7be', '#6fd5cd', '#127a72', '#ffffff'],
    light: ['#0f7a72', '#0b615b', '#0f7a72', '#ffffff'],
  },
  violet: {
    dark: ['#b9a2ff', '#cab8ff', '#6a4bd6', '#ffffff'],
    light: ['#6a4bd6', '#5638b8', '#6a4bd6', '#ffffff'],
  },
  graphite: {
    dark: ['#9aa1b0', '#b4bac7', '#555c6a', '#ffffff'],
    light: ['#4c5361', '#3b414d', '#4c5361', '#ffffff'],
  },
};

export function computeMockCssVars(
  dark: boolean,
  accent: AccentName,
  customAccent?: string,
  surfaceName?: string,
): Record<string, string> {
  const base = { ...(dark ? NOCNY2_CSS_VARS : PAPIER2_CSS_VARS) };
  if (dark && surfaceName === 'graphite') {
    base['--brulion-bg'] = '#1e1f24';
    base['--brulion-bg-elevated'] = '#27292f';
    base['--brulion-bg-sunken'] = '#16171b';
    base['--brulion-bg-rail'] = '#16171b';
    base['--brulion-bg-pane'] = '#16171b';
  } else if (dark && surfaceName === 'ink') {
    base['--brulion-bg'] = '#1e1d1a';
    base['--brulion-bg-elevated'] = '#282723';
    base['--brulion-bg-sunken'] = '#151412';
    base['--brulion-bg-rail'] = '#151412';
    base['--brulion-bg-pane'] = '#151412';
  } else if (dark && surfaceName === 'black') {
    base['--brulion-bg'] = '#000000';
    base['--brulion-bg-elevated'] = '#0d0f13';
    base['--brulion-bg-sunken'] = '#08090b';
    base['--brulion-bg-rail'] = '#08090b';
    base['--brulion-bg-pane'] = '#08090b';
  } else if (dark && surfaceName === 'slate') {
    base['--brulion-bg'] = '#1c2130';
    base['--brulion-bg-elevated'] = '#232a3b';
    base['--brulion-bg-sunken'] = '#171b28';
    base['--brulion-bg-rail'] = '#171b28';
    base['--brulion-bg-pane'] = '#171b28';
  } else if (!dark && surfaceName === 'paper') {
    base['--brulion-bg'] = '#fbf7ee';
    base['--brulion-bg-elevated'] = '#fffdf7';
    base['--brulion-bg-sunken'] = '#f3eee2';
    base['--brulion-bg-rail'] = '#f3eee2';
    base['--brulion-bg-pane'] = '#f3eee2';
  } else if (!dark && surfaceName === 'white') {
    base['--brulion-bg'] = '#ffffff';
    base['--brulion-bg-elevated'] = '#ffffff';
    base['--brulion-bg-sunken'] = '#f4f5f7';
    base['--brulion-bg-rail'] = '#f4f5f7';
    base['--brulion-bg-pane'] = '#f4f5f7';
  }
  const cleanCustom =
    accent === 'custom' && customAccent && /^#[0-9a-f]{6}$/i.test(customAccent.trim())
      ? customAccent.trim().toLowerCase()
      : null;
  if (cleanCustom) {
    base['--brulion-accent'] = cleanCustom;
    base['--brulion-accent-hover'] = cleanCustom;
    base['--brulion-accent-text'] = cleanCustom;
    base['--brulion-accent-solid'] = cleanCustom;
    base['--brulion-accent-on'] = '#ffffff';
    base['--brulion-margin-tick-edit'] = cleanCustom;
    base['--brulion-selection'] = `${cleanCustom}${dark ? '4d' : '33'}`;
    return base;
  }
  const preset =
    (accent !== 'custom' ? ACCENT_OVERRIDES[accent] : undefined) ?? ACCENT_OVERRIDES.coral;
  const [mark, text, solid, onAccent] = dark ? preset.dark : preset.light;
  base['--brulion-accent'] = mark;
  base['--brulion-accent-hover'] = text;
  base['--brulion-accent-text'] = text;
  base['--brulion-accent-solid'] = solid;
  base['--brulion-accent-on'] = onAccent;
  base['--brulion-margin-tick-edit'] = mark;
  base['--brulion-selection'] = `${mark}${dark ? '4d' : '33'}`;
  return base;
}


export const PREVIEW_SVG_NOCNY2 = `data:image/svg+xml;utf8,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 280"><rect width="480" height="280" fill="#08080a"/><rect x="18" y="18" width="44" height="244" rx="10" fill="#0e0e11"/><rect x="74" y="18" width="110" height="244" rx="10" fill="#141417"/><rect x="196" y="18" width="266" height="244" rx="12" fill="#000000"/><rect x="220" y="42" width="3" height="192" rx="1.5" fill="#ff7a66" opacity="0.55"/><circle cx="221.5" cy="92" r="4.5" fill="#ff7a66"/><rect x="215" y="138" width="11" height="3" rx="1.5" fill="#f2b33d"/><rect x="215" y="176" width="11" height="3" rx="1.5" fill="#b9a2ff"/><rect x="242" y="54" width="160" height="12" rx="4" fill="#ededf0"/><rect x="242" y="86" width="188" height="8" rx="4" fill="#a9a9b1"/><rect x="242" y="134" width="150" height="8" rx="4" fill="#a9a9b1"/><rect x="242" y="172" width="174" height="8" rx="4" fill="#a9a9b1"/></svg>',
)}`;

export const PREVIEW_SVG_TAURI_RPC = `data:image/svg+xml;utf8,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 280"><rect width="480" height="280" fill="#0e0e11"/><rect x="28" y="88" width="132" height="104" rx="12" fill="#1c1c20" stroke="#3a3a42"/><text x="94" y="136" fill="#ededf0" font-family="sans-serif" font-size="14" text-anchor="middle" font-weight="600">React Web UI</text><text x="94" y="158" fill="#a9a9b1" font-family="monospace" font-size="11" text-anchor="middle">Nocny 2</text><rect x="320" y="88" width="132" height="104" rx="12" fill="#1c1c20" stroke="#ff7a66"/><text x="386" y="136" fill="#ededf0" font-family="sans-serif" font-size="14" text-anchor="middle" font-weight="600">Rust Core</text><text x="386" y="158" fill="#7fd1a8" font-family="monospace" font-size="11" text-anchor="middle">brulion-*</text><line x1="166" y1="126" x2="312" y2="126" stroke="#86b7ff" stroke-width="2"/><line x1="312" y1="158" x2="166" y2="158" stroke="#b9a2ff" stroke-width="2"/><text x="240" y="116" fill="#86b7ff" font-family="monospace" font-size="11" text-anchor="middle">invoke(rpc)</text><text x="240" y="178" fill="#b9a2ff" font-family="monospace" font-size="11" text-anchor="middle">brulion:event</text></svg>',
)}`;

export interface MockTransportOptions {
  language?: UiLanguage;
  dark?: boolean;
  outlineStyle?: OutlineStyle;
  seedConflictStatus?: boolean;
  startLocked?: boolean;
  platform?: BootstrapResult['platform'];
}

/**
 * Stateful in-memory mock backend for browser dev/preview and Vitest.
 * Mirrors the exact Rust RPC contract and emits real `ShellEvent`s on state changes.
 */
/**
 * A complete settings snapshot with the mock backend's defaults (Rust always writes every field
 * of `AppSettingsSnapshot`), with `overrides` on top. Tests build their settings from it.
 */
export function mockAppSettings(overrides: Partial<AppSettingsSnapshot> = {}): AppSettingsSnapshot {
  return {
    language: 'pl',
    dark: true,
    newLook: true,
    accent: 'coral',
    outlineStyle: 'dots',
    reduceMotion: false,
    defaultNoteMode: 'outline',
    remindersEnabled: true,
    snoozeMinutes: 10,
    alarmRingMinutes: 10,
    notifyMissed: true,
    backgroundCheckMinutes: 30,
    reminderSound: { mode: 'default', uri: '', title: '' },
    alarmSound: { mode: 'default', uri: '', title: '' },
    themeMode: 'system',
    customAccent: '',
    lightSurface: 'papier2',
    darkSurface: 'nocny2',
    interfaceScale: 100,
    sidebarWidth: 248,
    showAllFileTypes: false,
    density: 'comfortable',
    uiFont: '',
    readingFont: '',
    monoFont: '',
    editorSourceMode: false,
    editorFont: '',
    editorFontSize: 15,
    editorLineSpacing: 160,
    editorWidth: 'normal',
    taskStatusHistory: true,
    wordCountShown: true,
    typewriterScrolling: false,
    pictureFrames: true,
    lightPictureBacking: false,
    codeLineNumbers: true,
    webPicturesShown: false,
    autoLoadXEmbeds: false,
    autoLoadYouTubeEmbeds: false,
    autoLoadMediaEmbeds: false,
    autoLoadSocialEmbeds: false,
    autoLoadLinkPreviews: false,
    autoSaveLinksOffline: false,
    propertiesExpanded: false,
    vimMode: false,
    ocrEnabled: false,
    ocrFormats: ['pdf', 'docx', 'pptx', 'odt', 'epub', 'xlsx'],
    ocrLanguages: 'pol+eng',
    semanticModel: 'bge-small-en-v1.5-q4',
    semanticAutoIndex: true,
    whisperModel: 'small',
    whisperLanguage: 'auto',
    whisperAutoTranscribe: false,
    whisperLiveDictation: false,
    extensionNotifications: true,
    biometricUnlock: false,
    screenSecurity: 'off',
    backgroundLockMinutes: 0,
    encryptionKeyTimeoutMinutes: 5,
    androidShareTargetMode: 'journal',
    androidShareImmediate: false,
    androidBackgroundCheckEnabled: true,
    androidBackgroundCheckMinutes: 60,
    androidAgentServiceEnabled: true,
    androidNativeSpellcheck: true,
    androidReminderRingtoneUri: '',
    androidReminderRingtoneTitle: '',
    androidAlarmRingtoneUri: '',
    androidAlarmRingtoneTitle: '',
    androidSafTreeUri: '',
    androidSafFolderName: '',
    ...overrides,
  };
}

/** The fields of a tab's target that Rust `same_target` (brulion-app-shell) compares; `blockId`
 * and the origin fields are not part of a tab's identity. */
const TAB_TARGET_IDENTITY = [
  'destination',
  'pageId',
  'threadId',
  'project',
  'tag',
  'date',
  'canvasId',
  'baseId',
  'filePath',
  'url',
  'extensionId',
  'viewId',
] as const satisfies ReadonlyArray<keyof NavigateTarget>;

export function sameTabTarget(a: NavigateTarget, b: NavigateTarget): boolean {
  // `?? undefined` folds a JSON `null` into "absent", as serde reads both as `None`.
  return TAB_TARGET_IDENTITY.every((key) => (a[key] ?? undefined) === (b[key] ?? undefined));
}

/** Rust `destination_label(DestinationKind::Journal, language)`: the fallback journal tab's title. */
export const JOURNAL_TAB_TITLE: Record<UiLanguage, string> = {
  en: 'Journal',
  pl: 'Dziennik',
  de: 'Tagebuch',
};

/**
 * What a locked shell answers (`is_rpc_allowed_while_locked` in the shell's `shell.rs`), besides
 * `widgets.snapshot` when its locked form is asked for.
 */
export const ANSWERED_WHILE_LOCKED: ReadonlySet<RpcMethodName> = new Set<RpcMethodName>([
  'lock.status',
  'lock.unlock',
  'lock.lock',
  'lock.activity',
  'app.bootstrap',
  'theme.getCssVariables',
  'settings.get',
  'vault.status',
]);

const DEFAULT_MOCK_RAIL_IDS = [
  'journals',
  'calendar',
  'tasks',
  'habits',
  'gym',
  'flashcards',
  'allPages',
  'tags',
  'graph',
  'search',
];
const DEFAULT_MOCK_PANEL_IDS = ['pages', 'favorites', 'recent'];
const DEFAULT_MOCK_MORE_IDS = [
  'favorite',
  'rename',
  'move',
  'history',
  'find',
  'replace',
  'newTab',
  'newWindow',
  'splitView',
  'sidePanel',
  'otherApp',
  'reveal',
  'qrCode',
  'pictureText',
  'addProperty',
  'ignoreTasks',
  'noteMode',
  'noteOptions',
  'notifications',
  'importNotes',
  'trash',
];
const DEFAULT_MOCK_BOTTOM_TABS = ['journals', 'calendar', 'tasks', 'search', 'allPages'];

export const buildMockLayoutDsl = (layout: {
  railItems: Array<{ id: string; visible: boolean; separatorAfter?: boolean }>;
  sidebarSections: Array<{ id: string; visible: boolean }>;
  tabBar: boolean;
  moreHidden: string[];
  bottomNavTabs: string[];
}) => {
  const railParts = layout.railItems.flatMap((item) => {
    const base = item.visible ? item.id : `-${item.id}`;
    return item.separatorAfter ? [base, '|'] : [base];
  });
  const panelParts = layout.sidebarSections.map((s) => (s.visible ? s.id : `-${s.id}`));
  const lines = [
    `#rail(${railParts.join(', ')})`,
    `#panel(${panelParts.join(', ')})`,
    `#tabs(${layout.tabBar ? 'bar' : '-bar'})`,
  ];
  if (layout.moreHidden.length > 0) {
    lines.push(`#more(${layout.moreHidden.map((id) => `-${id}`).join(', ')})`);
  }
  lines.push(`#bottom(${layout.bottomNavTabs.slice(0, 5).join(', ')})`);
  return `${lines.join('\n')}\n`;
};

export const createDefaultMockLayout = () => {
  const base = {
    sidebarHidden: false,
    sidebarSections: DEFAULT_MOCK_PANEL_IDS.map((id) => ({ id, visible: true, separatorAfter: false })),
    railItems: DEFAULT_MOCK_RAIL_IDS.map((id) => ({ id, visible: true, separatorAfter: false })),
    railExpands: true,
    bottomNavTabs: [...DEFAULT_MOCK_BOTTOM_TABS],
    moreHidden: [] as string[],
    tabBar: true,
    layoutFollowsNotebook: true,
    warnings: [] as string[],
    availableMoreIds: [...DEFAULT_MOCK_MORE_IDS],
    maxBottomTabs: 5,
  };
  return { ...base, dslText: buildMockLayoutDsl(base) };
};

export const MOCK_RETRY_DELAYS_MS = [30_000, 60_000, 120_000, 300_000, 900_000];
export const PERIODIC_PATH = /^journals\/(\d{4})-(?:W(\d{2})|(\d{2}))\.md$/;
