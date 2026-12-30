import type {
  AgentProposedChange,
  AgentProposedChangeInput,
  AgentQuestionCard,
  AgentQuestionCardInput,
  AgentThread,
  AttachmentItem,
  CalendarItem,
  ExtensionSummary,
  LinkedDevice,
  NotificationItem,
  PageDetail,
  RecentVault,
  SyncStatus,
  TabItem,
  TaskItem,
  UpcomingReminder,
} from '../../protocol';
import { PREVIEW_SVG_NOCNY2, PREVIEW_SVG_TAURI_RPC } from './theme';

/** An agent's proposed change as Rust reads it: left-out keys take their zero values. */
export const mockProposedChange = (c: AgentProposedChangeInput): AgentProposedChange => ({
  id: c.id,
  pageId: c.pageId,
  title: c.title,
  action: c.action ?? '',
  before: c.before ?? '',
  after: c.after ?? '',
  addedLines: c.addedLines ?? 0,
  removedLines: c.removedLines ?? 0,
  summary: c.summary ?? '',
  status: c.status ?? '',
});

/** An agent's question card as Rust reads it: left-out keys take their zero values. */
export const mockQuestionCard = (q: AgentQuestionCardInput): AgentQuestionCard => ({
  ...q,
  options: q.options ?? [],
  allowCustom: q.allowCustom ?? false,
});

export function createSeedUserMacros(): Array<{
  id: string;
  name: string;
  trigger: string;
  body: string;
  description: string;
  builtIn: boolean;
  updatedAtMs: number;
}> {
  return [
  {
    id: 'builtin-today',
    name: 'Today’s date',
    trigger: 'today',
    body: '{{date}}',
    description: 'Inserts current ISO date (YYYY-MM-DD)',
    builtIn: true,
    updatedAtMs: 0,
  },
  {
    id: 'builtin-now',
    name: 'Date & time',
    trigger: 'now',
    body: '{{date}} {{time}}',
    description: 'Inserts current timestamp',
    builtIn: true,
    updatedAtMs: 0,
  },
  {
    id: 'builtin-meeting',
    name: 'Meeting notes',
    trigger: 'meeting',
    body: '## Meeting: {{args}} ({{date}})\n- Attendees: \n- Decisions:\n  - \n- [ ] Follow-up',
    description: 'Quick meeting section template',
    builtIn: true,
    updatedAtMs: 0,
  },
  {
    id: 'builtin-review',
    name: 'Daily review',
    trigger: 'daily-review',
    body: '### Review {{date}}\n- Key win: {{arg1}}\n- Learned: \n- Tomorrow’s priority: ',
    description: 'Short end-of-day journal reflection',
    builtIn: true,
    updatedAtMs: 0,
  },
];
}

export function createSeedRecentVaults(): RecentVault[] {
  return [
  { name: 'Brulion roboczy', path: '~/Brulion', lastOpened: 'dziś', syncLabel: 'Syncthing' },
  { name: 'Notatki prywatne', path: '~/Dokumenty/Prywatne', lastOpened: '3 dni temu', syncLabel: 'Lokalny' },
];
}

export function createSeedSyncStatus(): SyncStatus {
  return {
  state: 'synced',
  lastSyncedAt: '13:20',
  conflictCount: 0,
  provider: 'Syncthing',
};
}

export function createSeedNextAlarm(): UpcomingReminder {
  return {
  id: 'rem-1',
  title: 'Sprawdzić połączenie RPC w Tauri v2',
  time: '17:30',
  countdown: 'za 4 godz.',
  isAlarm: true,
  pageId: 'journal-2026-12-07',
  blockId: 'j-today-2',
};
}

export function populateInitialPages(seedPage: (detail: Omit<PageDetail, 'content'> & { content?: string }) => void): void {
  seedPage({
    id: 'journal-2026-12-07',
    title: 'poniedziałek, 7 grudnia 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '13:22',
    properties: [{ key: 'dzień', value: '2026-12-07' }],
    tags: ['design', 'tauri', 'rust'],
    blocks: [
      {
        id: 'j-today-1',
        indent: 0,
        text: 'Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.',
        links: ['Nocny 2 — założenia'],
        tags: ['design'],
        hasChildren: true,
        collapsed: false,
        ticks: [{ kind: 'edit', label: 'edytujesz', description: 'Editing this block' }],
      },
      {
        id: 'j-today-1a',
        indent: 1,
        text: 'Sprawdzić, że wszystkie panele rozdzielają się odcieniem bez linii 1 px.',
        tags: ['design'],
      },
      {
        id: 'j-today-2',
        indent: 0,
        text: 'Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]]',
        isTask: true,
        done: false,
        reminder: '17:30',
        links: ['Architektura Tauri'],
        tags: ['rust', 'tauri'],
        ticks: [
          {
            kind: 'reminder',
            label: '17:30',
            description: 'Alarm at 17:30: Sprawdzić połączenie RPC w Tauri v2',
            targetId: 'rem-1',
          },
        ],
      },
      {
        id: 'j-today-3',
        indent: 0,
        text: 'Domknąć kontrast etykiet marginesu w obu trybach',
        isTask: true,
        done: false,
        due: 'nd 6 gru',
        overdue: true,
        tags: ['design'],
        ticks: [
          {
            kind: 'overdue',
            label: '−1 d',
            description: 'Overdue task by 1 day',
            targetId: 'task-1',
          },
        ],
      },
      {
        id: 'j-today-4',
        indent: 0,
        text: 'Agent przygotował mapę `--brulion-*` z `brulion-app-ui::palette` #rust',
        tags: ['rust'],
        ticks: [
          {
            kind: 'agent',
            label: 'agent',
            description: 'Updated by coding agent in brulion',
            targetId: 'thread-1',
          },
        ],
      },
    ],
  });

  seedPage({
    id: 'journal-2026-12-06',
    title: 'niedziela, 6 grudnia 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: 'wczoraj',
    properties: [{ key: 'dzień', value: '2026-12-06' }],
    tags: ['notatki', 'czytanie'],
    blocks: [
      {
        id: 'j-yest-1',
        indent: 0,
        text: 'Spokojna sesja czytania i porządkowania [[Lektury i szkice]] #czytanie',
        links: ['Lektury i szkice'],
        tags: ['czytanie'],
      },
      {
        id: 'j-yest-2',
        indent: 0,
        text: 'Zestawienie wymagań do [[Plan wydania 0.35]]',
        links: ['Plan wydania 0.35'],
        hasChildren: true,
        collapsed: true,
        hiddenCount: 2,
      },
      {
        id: 'j-yest-2a',
        indent: 1,
        text: 'Skróty klawiszowe konspektu i zawężanie widoku bloku',
      },
      {
        id: 'j-yest-2b',
        indent: 1,
        text: 'Kopie zapasowe, import/eksport i widok rozszerzeń',
      },
    ],
  });

  seedPage({
    id: 'journal-2026-12-04',
    title: 'piątek, 4 grudnia 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '4 gru',
    properties: [{ key: 'dzień', value: '2026-12-04' }],
    tags: ['sync'],
    blocks: [
      {
        id: 'j-fri-1',
        indent: 0,
        text: 'Test synchronizacji na urządzeniu mobilnym bez konfliktów #sync',
        tags: ['sync'],
      },
    ],
  });

  seedPage({
    id: 'page-nocny2',
    title: 'Nocny 2 — założenia',
    folderId: 'folder-projects',
    folderName: 'Projekty',
    mode: 'outline',
    favorite: true,
    updatedAt: 'dziś 11:40',
    properties: [
      { key: 'status', value: 'aktywny' },
      { key: 'obszar', value: 'interfejs' },
      { key: 'kontrast', value: 'WCAG AA 4.5:1' },
    ],
    tags: ['design', 'design/nocny2'],
    blocks: [
      {
        id: 'p-n2-1',
        indent: 0,
        text: '## Jedno ciepłe światło i żywy margines',
        tags: ['design'],
      },
      {
        id: 'p-n2-2',
        indent: 0,
        text: 'Prawdziwa czerń pod treścią notatki (`#000000`), a pięć stopni powierzchni rozdziela panele bez linii 1 px.',
        blockId: 'nocny-surfaces',
        hasChildren: true,
        collapsed: false,
        ticks: [{ kind: 'edit', label: 'edytujesz', description: 'Editing this block' }],
      },
      {
        id: 'p-n2-3',
        indent: 1,
        text: 'Trzy głosy typografii: Literata do czytania, Inter do obsługi, JetBrains Mono do liczb i dat.',
      },
      {
        id: 'p-n2-4',
        indent: 0,
        text: '## Powiązane dokumenty',
      },
      {
        id: 'p-n2-5',
        indent: 0,
        text: 'Kontrakt powłoki opisany w [[Architektura Tauri]] oraz harmonogram w [[Plan wydania 0.35]] #design/nocny2',
        links: ['Architektura Tauri', 'Plan wydania 0.35'],
        tags: ['design/nocny2'],
      },
    ],
  });

  seedPage({
    id: 'page-tauri',
    title: 'Architektura Tauri',
    folderId: 'folder-projects',
    folderName: 'Projekty',
    mode: 'outline',
    favorite: true,
    updatedAt: 'dziś 10:15',
    properties: [
      { key: 'backend', value: 'Rust 2024' },
      { key: 'frontend', value: 'React 19 + Vite' },
    ],
    tags: ['rust', 'tauri'],
    blocks: [
      {
        id: 'p-t-1',
        indent: 0,
        text: '## Zero duplikacji logiki biznesowej',
      },
      {
        id: 'p-t-2',
        indent: 0,
        text: 'Całe parsowanie Markdown, indeksowanie, zadania, kalendarz, szyfrowanie i AI działają w crate’ach `brulion-*` #rust',
        tags: ['rust'],
      },
      {
        id: 'p-t-3',
        indent: 0,
        text: '## Kontrakt RPC i zdarzeń',
      },
      {
        id: 'p-t-4',
        indent: 0,
        text: 'Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event` — patrz też [[Nocny 2 — założenia]] #tauri',
        links: ['Nocny 2 — założenia'],
        tags: ['tauri'],
        ticks: [
          {
            kind: 'agent',
            label: 'agent',
            description: 'Checked against brulion-app-ui palette.rs',
            targetId: 'thread-1',
          },
        ],
      },
    ],
  });

  seedPage({
    id: 'page-release',
    title: 'Plan wydania 0.35',
    folderId: 'folder-projects',
    folderName: 'Projekty',
    mode: 'outline',
    favorite: false,
    updatedAt: 'wczoraj',
    properties: [
      { key: 'cel', value: 'Faza 9 M1A' },
      { key: 'gałąź', value: 't3/rust-phase9-web-foundation' },
    ],
    tags: ['wydanie', 'rust'],
    blocks: [
      {
        id: 'p-r-1',
        indent: 0,
        text: '## Kamień milowy 1A',
      },
      {
        id: 'p-r-2',
        indent: 0,
        text: 'Zweryfikować bundlowanie 12 fontów UI w Vite',
        isTask: true,
        done: false,
        due: 'sob 5 gru',
        overdue: true,
        tags: ['tauri'],
        ticks: [{ kind: 'overdue', label: '−2 d', description: 'Overdue task by 2 days' }],
      },
      {
        id: 'p-r-3',
        indent: 0,
        text: 'Uruchomić `npm run check && npm run build` w CI #wydanie',
        isTask: true,
        done: false,
        tags: ['wydanie'],
      },
    ],
  });

  seedPage({
    id: 'page-books',
    title: 'Lektury i szkice',
    folderId: 'folder-notes',
    folderName: 'Notatki',
    mode: 'document',
    favorite: false,
    updatedAt: '3 gru',
    properties: [{ key: 'temat', value: 'typografia' }],
    tags: ['czytanie', 'notatki'],
    blocks: [
      {
        id: 'p-b-1',
        indent: 0,
        text: '## Notatki z lektury o składzie tekstu',
      },
      {
        id: 'p-b-2',
        indent: 0,
        text: 'Szerokość kolumny 680 px daje około 70–85 znaków w wierszu i pozwala czytać bez zmęczenia oczu #czytanie #notatki',
        tags: ['czytanie', 'notatki'],
      },
    ],
  });

  seedPage({
    id: 'page-template-daily',
    title: 'Szablon dnia',
    folderId: 'folder-templates',
    folderName: 'Szablony',
    mode: 'outline',
    favorite: false,
    updatedAt: '1 gru',
    properties: [{ key: 'typ', value: 'szablon' }],
    tags: ['notatki'],
    blocks: [
      { id: 'p-tpl-1', indent: 0, text: '## Priorytety na dziś' },
      { id: 'p-tpl-2', indent: 0, text: 'Jedno najważniejsze zadanie', isTask: true, done: false },
      { id: 'p-tpl-3', indent: 0, text: '## Notatki robocze' },
    ],
  });
}

export function createSeedTasks(): TaskItem[] {
  return [
  {
    id: 'task-1',
    text: 'Domknąć kontrast etykiet marginesu w obu trybach',
    done: false,
    status: 'todo',
    section: 'overdue',
    dueLabel: 'nd 6 gru, zaległe',
    overdue: true,
    priority: 'high',
    tags: ['design'],
    pageId: 'journal-2026-12-07',
    pageTitle: 'poniedziałek, 7 grudnia 2026',
  },
  {
    id: 'task-2',
    text: 'Zweryfikować bundlowanie 12 fontów UI w Vite',
    done: false,
    status: 'todo',
    section: 'overdue',
    dueLabel: 'sob 5 gru, zaległe',
    overdue: true,
    tags: ['tauri'],
    pageId: 'page-release',
    pageTitle: 'Plan wydania 0.35',
  },
  {
    id: 'task-3',
    text: 'Sprawdzić połączenie RPC w Tauri v2',
    done: false,
    status: 'todo',
    section: 'today',
    dueLabel: 'dziś',
    reminderLabel: '17:30',
    priority: 'high',
    tags: ['rust', 'tauri'],
    pageId: 'journal-2026-12-07',
    pageTitle: 'poniedziałek, 7 grudnia 2026',
  },
  {
    id: 'task-4',
    text: 'Przejrzeć wątek agenta w projekcie brulion',
    done: false,
    status: 'todo',
    section: 'today',
    dueLabel: 'dziś',
    tags: ['agenci'],
    pageId: 'page-tauri',
    pageTitle: 'Architektura Tauri',
  },
  {
    id: 'task-5',
    text: 'Napisać notatkę o synchronizacji WebDAV',
    done: false,
    status: 'todo',
    section: 'tomorrow',
    dueLabel: 'wt 8 gru',
    tags: ['sync'],
    pageId: 'page-release',
    pageTitle: 'Plan wydania 0.35',
  },
  {
    id: 'task-6',
    text: 'Porządek w tagach i linkach zwrotnych',
    done: false,
    status: 'todo',
    section: 'thisWeek',
    dueLabel: 'czw 10 gru',
    recurrenceLabel: 'Co tydzień',
    tags: ['notatki'],
    pageId: 'page-books',
    pageTitle: 'Lektury i szkice',
  },
  {
    id: 'task-7',
    text: 'Szkic mobilnego paska narzędzi edytora',
    done: false,
    status: 'todo',
    section: 'later',
    dueLabel: 'pon 14 gru',
    tags: ['design'],
    pageId: 'page-nocny2',
    pageTitle: 'Nocny 2 — założenia',
  },
  {
    id: 'task-8',
    text: 'Zmapować zmienne CSS z brulion-app-ui::palette',
    done: true,
    status: 'done',
    section: 'today',
    dueLabel: 'dziś',
    tags: ['rust', 'design'],
    pageId: 'page-nocny2',
    pageTitle: 'Nocny 2 — założenia',
  },
];
}

export function createSeedCalendarItems(): CalendarItem[] {
  return [
  {
    id: 'cal-1',
    date: '2026-12-05',
    title: 'Zweryfikować bundlowanie 12 fontów UI',
    kind: 'overdue',
    pageId: 'page-release',
  },
  {
    id: 'cal-2',
    date: '2026-12-06',
    title: 'Domknąć kontrast etykiet marginesu',
    kind: 'overdue',
    pageId: 'journal-2026-12-07',
  },
  {
    id: 'cal-3',
    date: '2026-12-07',
    time: '10:00',
    title: 'Przegląd projektu Nocny 2',
    kind: 'event',
    pageId: 'page-nocny2',
  },
  {
    id: 'cal-4',
    date: '2026-12-07',
    time: '17:30',
    title: 'Sprawdzić połączenie RPC w Tauri v2',
    kind: 'alarm',
    pageId: 'journal-2026-12-07',
  },
  {
    id: 'cal-5',
    date: '2026-12-08',
    time: '09:00',
    title: 'Notatka o synchronizacji WebDAV',
    kind: 'reminder',
    pageId: 'page-release',
  },
  {
    id: 'cal-6',
    date: '2026-12-10',
    time: '14:00',
    title: 'Porządek w tagach i linkach',
    kind: 'task',
    pageId: 'page-books',
  },
  {
    id: 'cal-7',
    date: '2026-12-14',
    time: '11:00',
    title: 'Szkic mobilnego paska narzędzi',
    kind: 'event',
    pageId: 'page-nocny2',
  },
];
}

export function createSeedDevices(): LinkedDevice[] {
  return [
  { id: 'dev-1', name: 'laptop-biuro', kind: 'laptop', online: true, runningCount: 1, waitingCount: 0 },
  { id: 'dev-2', name: 'telefon', kind: 'phone', online: false, runningCount: 0, waitingCount: 0 },
];
}

export function createSeedThreads(): AgentThread[] {
  return [
  {
    id: 'thread-1',
    title: 'Mapowanie tokenów Nocny 2 do zmiennych CSS',
    project: 'brulion',
    branch: 't3/rust-phase9-web-foundation',
    model: 'Claude Sonnet',
    mode: 'build',
    state: 'waiting',
    updatedAgo: '2 min',
    updatedAtMs: Date.UTC(2026, 11, 7, 9, 5),
    unread: true,
    changedFilesCount: 3,
    messages: [
      {
        id: 'm-1',
        role: 'user',
        text: 'Sprawdź zgodność zmiennych `--brulion-*` z `palette.rs` i zweryfikuj budowanie fontów.',
        timestamp: '13:16',
      },
      {
        id: 'm-2',
        role: 'assistant',
        text: 'Zweryfikowałem wszystkie role kolorów w `brulion-app-ui::palette::css_variables()` dla `nocny2` i `papier2`. Zanim uruchomię zestaw testów, potrzebuję zgody na wykonanie polecenia.',
        timestamp: '13:18',
        workLog: 'Przeczytano 3 pliki · zmieniono 3 pliki',
        changedFiles: ['web/src/styles/tokens.css', 'web/src/styles/fonts.css', 'web/vite.config.ts'],
        plan: [
          { id: 's1', label: 'Porównać nazwy zmiennych z palette.rs', status: 'done' },
          { id: 's2', label: 'Uruchomić walidację typów i testy w web/', status: 'waiting' },
          { id: 's3', label: 'Sprawdzić wygenerowane 12 plików TTF', status: 'pending' },
        ],
        approval: {
          id: 'appr-1',
          summary: 'Agent chce uruchomić polecenie',
          reason: 'Weryfikacja TypeScript, oxlint oraz Vitest przed zatwierdzeniem zmian.',
          command: 'npm run check && npm run build',
        },
      },
    ],
  },
  {
    id: 'thread-2',
    title: 'Podsumowanie notatek z tygodnia',
    project: 'Notatki',
    model: 'Gemini Pro',
    mode: 'notes',
    state: 'working',
    updatedAgo: 'teraz',
    updatedAtMs: Date.UTC(2026, 11, 7, 9, 10),
    changedFilesCount: 0,
    messages: [
      {
        id: 'm-3',
        role: 'user',
        text: 'Zbierz otwarte decyzje z ostatnich wpisów w dzienniku i strony Nocny 2.',
        timestamp: '13:21',
      },
      {
        id: 'm-4',
        role: 'assistant',
        text: 'Analizuję wpisy z 4–7 grudnia oraz notatkę `Nocny 2 — założenia`. Najważniejsze wątki to kontrast etykiet na marginesie i kontrakt RPC pod Tauri v2.',
        timestamp: '13:22',
        workLog: 'Przeczytano 4 strony',
      },
    ],
  },
  {
    id: 'thread-3',
    title: 'Przegląd kontraktu RPC dla WASM',
    project: 'brulion',
    branch: 'main',
    model: 'Claude Sonnet',
    mode: 'plan',
    state: 'idle',
    updatedAgo: '2 godz.',
    updatedAtMs: Date.UTC(2026, 11, 7, 9, 15),
    changedFilesCount: 1,
    messages: [
      {
        id: 'm-5',
        role: 'user',
        text: 'Zaproponuj minimalny interfejs transportu dla brulion-wasm.',
        timestamp: '11:10',
      },
      {
        id: 'm-6',
        role: 'assistant',
        text: 'Wystarczy synchroniczne lub asynchroniczne `rpc(method, paramsJson)` oraz `subscribe(listener)` zwracające funkcję wypisującą.',
        timestamp: '11:11',
        workLog: 'Pracował przez 14 s · przeczytano 2 pliki',
      },
    ],
  },
];
}

export function createSeedTabs(): TabItem[] {
  return [
  { id: 'tab-journal', title: 'Dziennik', target: { destination: 'journal' } },
  {
    id: 'tab-nocny2',
    title: 'Nocny 2 — założenia',
    target: { destination: 'page', pageId: 'page-nocny2' },
  },
  ];
}

export function createSeedExtensions(): ExtensionSummary[] {
  return [
  {
    id: 'ext-gym',
    name: 'Siłownia',
    description: 'Dziennik treningów, serie, ciężary i historia progresu w notatkach.',
    enabled: true,
    builtIn: true,
    trusted: true,
    // As the plugins register them (rust/crates/brulion-wasm-plugins/builtin/commands.json).
    commands: [
      { id: 'start', title: 'Siłownia: zacznij trening' },
      { id: 'from-catalog', title: 'Siłownia: ćwiczenie z katalogu' },
      { id: 'weight', title: 'Siłownia: zapisz masę ciała' },
    ],
  },
  {
    id: 'ext-habits',
    name: 'Nawyki',
    description: 'Codzienne nawyki, ciągi dni i przegląd regularności w dzienniku.',
    enabled: true,
    builtIn: true,
    trusted: true,
    commands: [
      { id: 'tick', title: 'Nawyki: odhacz nawyk' },
      { id: 'add', title: 'Nawyki: dodaj nawyk' },
    ],
  },
  {
    id: 'ext-flashcards',
    name: 'Fiszki',
    description: 'Powtórki FSRS tworzone bezpośrednio z bloków notatek.',
    enabled: true,
    builtIn: true,
    trusted: true,
    commands: [],
  },
  {
    id: 'ext-assistant',
    name: 'Asystent',
    description: 'Szablony promptów, makra i skróty robocze dla agentów AI.',
    enabled: true,
    builtIn: true,
    trusted: true,
    commands: [],
  },
  {
    id: 'ext-notebook-scripts',
    name: 'Skrypty brulionu (Luau)',
    description: 'Własne rozszerzenia i makra użytkownika z folderu .brulion/extensions.',
    enabled: false,
    builtIn: false,
    trusted: false,
    commands: [{ id: 'reload-scripts', title: 'Przeładuj skrypty' }],
  },
];
}

export function createSeedAttachments(): AttachmentItem[] {
  return [
  {
    id: 'att-nocny2-layers',
    path: 'assets/nocny2-layers-diagram.svg',
    name: 'nocny2-layers-diagram.svg',
    kind: 'image',
    sizeBytes: 184_320,
    updatedAt: '2026-12-07 11:35',
    referencedBy: [
      { pageId: 'page-nocny2', pageTitle: 'Nocny 2 — założenia' },
      { pageId: 'journal-2026-12-07', pageTitle: 'poniedziałek, 7 grudnia 2026' },
    ],
    previewUrl: PREVIEW_SVG_NOCNY2,
  },
  {
    id: 'att-tauri-rpc',
    path: 'assets/tauri-rpc-architecture.svg',
    name: 'tauri-rpc-architecture.svg',
    kind: 'image',
    sizeBytes: 242_688,
    updatedAt: '2026-12-07 10:12',
    referencedBy: [{ pageId: 'page-tauri', pageTitle: 'Architektura Tauri' }],
    previewUrl: PREVIEW_SVG_TAURI_RPC,
  },
  {
    id: 'att-redesign-spec-pdf',
    path: 'assets/brulion-nocny2-spec.pdf',
    name: 'brulion-nocny2-spec.pdf',
    kind: 'pdf',
    sizeBytes: 2_845_120,
    updatedAt: '2026-12-06 19:40',
    referencedBy: [
      { pageId: 'page-nocny2', pageTitle: 'Nocny 2 — założenia' },
      { pageId: 'page-release', pageTitle: 'Plan wydania 0.35' },
    ],
    pageCount: 12,
    ocrSnippet:
      'Nocny 2 — specyfikacja powierzchni i typografii. Prawdziwa czerń #000000 pod notatką, pięć warstw szarości bez linii 1 px między panelami. Kontrast tekstu >= 4.5:1 dla każdego poziomu oraz żywy margines po lewej stronie tekstu.',
  },
  {
    id: 'att-typography-pdf',
    path: 'assets/literata-typografia-sklad.pdf',
    name: 'literata-typografia-sklad.pdf',
    kind: 'pdf',
    sizeBytes: 1_512_960,
    updatedAt: '2026-12-03 15:20',
    referencedBy: [{ pageId: 'page-books', pageTitle: 'Lektury i szkice' }],
    pageCount: 6,
    ocrSnippet:
      'Rozdział 3: Szerokość łamu 680 px daje optymalne 70–85 znaków w wierszu. Literata do treści, Inter do interfejsu, JetBrains Mono z cyframi tabelarycznymi (tnum) dla pomiarów i dat.',
  },
  {
    id: 'att-voice-standup',
    path: 'assets/notatka-glosowa-2026-12-07.m4a',
    name: 'notatka-glosowa-2026-12-07.m4a',
    kind: 'audio',
    sizeBytes: 942_080,
    updatedAt: '2026-12-07 09:05',
    referencedBy: [{ pageId: 'journal-2026-12-07', pageTitle: 'poniedziałek, 7 grudnia 2026' }],
    ocrSnippet:
      'Transkrypcja: Sprawdzić globalne wyszukiwanie i zamianę pod Ctrl+Shift+H oraz blokadę szyfrowanego brulionu z poziomu paska stanu.',
  },
  {
    id: 'att-release-checklist-csv',
    path: 'assets/release-0.35-checklist.csv',
    name: 'release-0.35-checklist.csv',
    kind: 'other',
    sizeBytes: 48_128,
    updatedAt: '2026-12-05 16:15',
    referencedBy: [{ pageId: 'page-release', pageTitle: 'Plan wydania 0.35' }],
  },
];
}

export function createSeedNotifications(): NotificationItem[] {
  return [
  {
    id: 'notif-1',
    kind: 'reminder',
    title: 'Alarm o 17:30: Sprawdzić połączenie RPC w Tauri v2',
    body: 'Dziennik · poniedziałek, 7 grudnia 2026',
    timestamp: '13:25',
    read: false,
    target: { destination: 'calendar' },
  },
  {
    id: 'notif-2',
    kind: 'agent',
    title: 'Agent czeka na Twoją decyzję',
    body: 'brulion · Zezwól na uruchomienie testów brulion-app-shell',
    timestamp: '13:18',
    read: false,
    target: { destination: 'agents', threadId: 'thread-1' },
  },
  {
    id: 'notif-3',
    kind: 'sync',
    title: 'Syncthing: wykryto 2 konflikty w notatkach',
    body: 'Dziennik/2026-12-07.md i Projekty/Architektura Tauri.md',
    timestamp: '13:12',
    read: false,
    target: { destination: 'settings' },
  },
  {
    id: 'notif-4',
    kind: 'backup',
    title: 'Utworzono automatyczną kopię zapasową',
    body: 'brulion-2026-12-07-0800.tar.zst · 4.62 MB',
    timestamp: '08:00',
    read: true,
    target: { destination: 'settings' },
  },
  {
    id: 'notif-5',
    kind: 'system',
    title: 'Zaindeksowano załączniki PDF i obrazy',
    body: '6 plików gotowych do podglądu w galerii Załączników',
    timestamp: 'wczoraj',
    read: true,
    target: { destination: 'attachments' },
  },
];
}
