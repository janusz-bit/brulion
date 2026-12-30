import type {
  BackupEntry,
  BookmarkItemDto,
  CanvasDocument,
  CodeProjectSummary,
  CommentItemDto,
  ConflictEntry,
  CssSnippetDto,
  DrawingSceneDto,
  FlashcardItem,
  FlashcardOcclusionImage,
  FlashcardsSettingsDto,
  GraphConfigDto,
  GymCatalogExerciseDto,
  GymPlanDto,
  GymWeighInDto,
  GymWorkoutDto,
  HabitEntry,
  IoFormatEntry,
  PageDetail,
  PeriodicNoteSummary,
  SavedTaskQuery,
  WorkspaceLayoutDto,
  ThemePageDto,
  TrashItemDto,
} from '../../protocol';

export function createSeedSavedSearches(): Array<{
  id: string;
  name: string;
  query: string;
  semantic: boolean;
  createdAt: string;
}> {
  return [
  {
    id: 'ss-open-rust',
    name: 'Rust tasks',
    query: 'tag:rust',
    semantic: false,
    createdAt: '2026-12-07',
  },
];
}

export function createSeedBackups(): BackupEntry[] {
  return [
  {
    name: 'brulion-2026-12-07-0800.tar.zst',
    createdAt: '2026-12-07 08:00',
    sizeBytes: 4_821_504,
    complete: true,
  },
  {
    name: 'brulion-2026-12-06-2100.tar.zst',
    createdAt: '2026-12-06 21:00',
    sizeBytes: 4_790_272,
    complete: true,
  },
  {
    name: 'brulion-2026-12-05-2100.tar.zst',
    createdAt: '2026-12-05 21:00',
    sizeBytes: 4_712_448,
    complete: true,
  },
];
}

export function createSeedImportFormats(): IoFormatEntry[] {
  return [
  {
    id: 'markdown',
    name: 'Markdown (.md)',
    extensions: ['.md', '.markdown'],
    description: 'Standardowe pliki Markdown z metadanymi YAML frontmatter.',
  },
  {
    id: 'obsidian',
    name: 'Obsidian Vault',
    extensions: ['.md', '.canvas'],
    description: 'Import folderu z wikilinkami, tagami oraz załącznikami.',
  },
  {
    id: 'logseq',
    name: 'Logseq Graph',
    extensions: ['.md', '.org'],
    description: 'Konspekt blokowy, zadania i wpisy dziennika.',
  },
  {
    id: 'enex',
    name: 'Evernote (.enex)',
    extensions: ['.enex'],
    description: 'Archiwum Evernote XML wraz z datami i tagami.',
  },
  {
    id: 'csv',
    name: 'CSV (.csv)',
    extensions: ['.csv', '.tsv'],
    description: 'Import arkuszy CSV/TSV z interaktywnym mapowaniem kolumn.',
  },
];
}

export function createSeedExportFormats(): IoFormatEntry[] {
  return [
  {
    id: 'markdown',
    name: 'Markdown (.md)',
    extensions: ['.md'],
    description: 'Czysty Markdown gotowy do repozytorium Git lub archiwizacji.',
  },
  {
    id: 'html',
    name: 'HTML (samodzielny)',
    extensions: ['.html'],
    description: 'Samodzielna strona HTML ze stylami Nocny 2 / Papier 2.',
  },
  {
    id: 'pdf',
    name: 'PDF do druku',
    extensions: ['.pdf'],
    description: 'Dokument PDF złożony w typografii Literata.',
  },
  {
    id: 'json',
    name: 'JSON (struktura bloków)',
    extensions: ['.json'],
    description: 'Pełny zrzut drzewa bloków, właściwości i powiązań.',
  },
];
}

export function createSeedProjects(): Omit<CodeProjectSummary, 'openThreads'>[] {
  return [
  {
    id: 'proj-brulion',
    name: 'brulion',
    path: '~/src/brulion',
    branch: 't3/rust-phase9-web-m2',
    dirtyCount: 3,
    worktreeCount: 2,
  },
  {
    id: 'proj-atrament',
    name: 'atrament-ui',
    path: '~/src/atrament-ui',
    branch: 'main',
    dirtyCount: 0,
    worktreeCount: 1,
  },
  {
    id: 'proj-notes',
    name: 'Notatki',
    path: '~/Brulion',
    branch: 'main',
    dirtyCount: 1,
    worktreeCount: 1,
  },
];

}

export function createSeedTrashRecords(): { item: TrashItemDto; page?: PageDetail }[] {
  return [
  {
    item: {
      trashPath: '.trash/Stary szkic (20261206-181500).md',
      originalPath: 'Stary szkic.md',
      title: 'Stary szkic',
      deletedAt: '2026-12-06 18:15',
      sizeBytes: 384,
    },
  },
];
}

export function createSeedPeriodicEntries(): PeriodicNoteSummary[] {
  return [
  {
    period: 'weekly',
    date: '2026-11-30',
    label: 'Tydzień 49 (30 listopada – 6 grudnia 2026)',
    path: 'journals/2026-W49.md',
    exists: true,
    pageId: 'journals/2026-W49.md',
  },
  {
    period: 'monthly',
    date: '2026-11-01',
    label: 'Listopad 2026',
    path: 'journals/2026-11.md',
    exists: true,
    pageId: 'journals/2026-11.md',
  },
];
}

export function populatePeriodicPages(seedPage: (detail: Omit<PageDetail, 'content'> & { content?: string }) => void): void {
  seedPage({
    id: 'journals/2026-W49.md',
    title: 'Tydzień 49 (30 listopada – 6 grudnia 2026)',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '6 gru',
    properties: [{ key: 'okres', value: 'weekly' }],
    tags: ['okresowe'],
    blocks: [
      { id: 'pw-49-1', indent: 0, text: 'Podsumowanie tygodnia 49: wdrożenie bloków bogatych.' },
    ],
  });

  seedPage({
    id: 'journals/2026-11.md',
    title: 'Listopad 2026',
    folderId: 'folder-journals',
    folderName: 'Dziennik',
    mode: 'outline',
    favorite: false,
    updatedAt: '30 lis',
    properties: [{ key: 'okres', value: 'monthly' }],
    tags: ['okresowe'],
    blocks: [
      { id: 'pm-11-1', indent: 0, text: 'Przegląd listopada: czysto-rustowa migracja powłoki.' },
    ],
  });
}

export function createSeedTemplates() {
  return new Map<string, { path: string; name: string; content: string }>([
  [
    'templates/Spotkanie.md',
    {
      path: 'templates/Spotkanie.md',
      name: 'Spotkanie',
      content: [
        '# {{title}}',
        '',
        '- Data: {{date}} {{time}} (tydzień {{week}}, {{month}})',
        '- Uczestnicy:',
        '- Ustalenia:',
        '- [ ] Dalsze kroki',
      ].join('\n'),
    },
  ],
  [
    'templates/Przeglad-projektu.md',
    {
      path: 'templates/Przeglad-projektu.md',
      name: 'Przegląd projektu',
      content: [
        '# {{title}}',
        '',
        '## Cel ({{month}})',
        '- Kluczowy rezultat na tydzień {{week}}',
        '',
        '## Ryzyka i decyzje',
        '- [ ] Zweryfikować założenia',
      ].join('\n'),
    },
  ],
]);

}

export function createSeedComments() {
  return new Map<string, CommentItemDto[]>([
  [
    'page-nocny2',
    [
      {
        id: 'cmt-seed-1',
        pageId: 'page-nocny2',
        author: 'Ania',
        body: 'Czy zostawiamy prawdziwą czerń #000000 w Nocny 2?',
        createdAt: '2026-12-07T10:15:00',
        quote: 'Prawdziwa czerń pod treścią notatki',
        resolved: false,
      },
      {
        id: 'cmt-seed-2',
        pageId: 'page-nocny2',
        author: 'Jan',
        body: 'Tak, z pięcioma stopniami powierzchni bez obramowań 1 px.',
        createdAt: '2026-12-07T10:22:00',
        parentId: 'cmt-seed-1',
        resolved: false,
      },
      {
        id: 'cmt-seed-3',
        pageId: 'page-nocny2',
        blockId: 'nocny-surfaces',
        author: 'Kasia',
        body: 'Sprawdzić kontrast pięciu stopni powierzchni na ekranie OLED i LCD — szczególnie żółć i szarości.',
        createdAt: '2026-12-07T11:05:00',
        quote: 'pięć stopni powierzchni',
        resolved: false,
      },
    ],
  ],
]);
}

export function createSeedThemePages(): ThemePageDto[] {
  return [
  {
    path: 'Motyw Sepia.md',
    pageId: 'Motyw Sepia.md',
    name: 'Sepia',
    description: 'Warm parchment & teal accent theme page',
    tokenCount: 5,
    issues: [],
    cssVariables: {
      '--brulion-accent': '#1f8a80',
      '--brulion-bg': '#14110c',
      '--brulion-bg-pane': '#1c1710',
      '--brulion-fg': '#f4ecd8',
      '--brulion-radius': '9px',
    },
  },
  {
    path: 'Motyw Nord.md',
    pageId: 'Motyw Nord.md',
    name: 'Nord Slate',
    description: 'Cool Nordic slate palette',
    tokenCount: 4,
    issues: [],
    cssVariables: {
      '--brulion-accent': '#88c0d0',
      '--brulion-bg': '#1b2029',
      '--brulion-bg-pane': '#232936',
      '--brulion-fg': '#eceff4',
    },
  },
];
}

export function createSeedDrawings() {
  return new Map<string, DrawingSceneDto>([
  [
    'assets/szkic-nocny2.svg',
    {
      path: 'assets/szkic-nocny2.svg',
      width: 800,
      height: 480,
      darkBacking: true,
      elements: [
        {
          id: 'drw-el-1',
          kind: 'rect',
          x: 60,
          y: 60,
          width: 220,
          height: 110,
          points: [],
          strokeColor: '#ff7a66',
          fillColor: '#261816',
          strokeWidth: 2,
        },
        {
          id: 'drw-el-2',
          kind: 'arrow',
          x: 280,
          y: 115,
          width: 140,
          height: 0,
          points: [
            { x: 280, y: 115, pressure: 0.5 },
            { x: 420, y: 115, pressure: 0.5 },
          ],
          strokeColor: '#9fc3e6',
          strokeWidth: 2,
        },
        {
          id: 'drw-el-3',
          kind: 'text',
          x: 84,
          y: 118,
          width: 170,
          height: 28,
          points: [],
          strokeColor: '#f5f5f7',
          strokeWidth: 3,
          text: 'Brulion SVG',
        },
      ],
      hash: 'drawing-1',
    },
  ],
  [
    'Szkic.excalidraw.md',
    {
      path: 'Szkic.excalidraw.md',
      width: 720,
      height: 440,
      darkBacking: false,
      elements: [
        {
          id: 'ex-1',
          kind: 'ellipse',
          x: 120,
          y: 90,
          width: 180,
          height: 110,
          points: [],
          strokeColor: '#1e1e1e',
          strokeWidth: 2,
        },
      ],
      hash: 'drawing-2',
    },
  ],
]);
}

export const cloneDrawingScene = (scene: DrawingSceneDto): DrawingSceneDto => ({
  ...scene,
  elements: scene.elements.map((el) => ({
    ...el,
    points: el.points.map((pt) => ({ ...pt })),
  })),
});


export function createSeedFlashcardsSettings(): FlashcardsSettingsDto {
  return {
  newPerDay: 20,
  desiredRetention: 90,
  tags: ['flashcards', 'fiszki'],
  singleLineSeparator: '::',
  singleLineReversedSeparator: ':::',
  multilineSeparator: '?',
  multilineReversedSeparator: '??',
  multilineEndMarker: '',
  clozeHighlights: true,
  clozeBold: false,
  clozeCurly: false,
  foldersAsDecks: false,
  typeAnswer: false,
  openRandomNote: false,
  reviewTags: [],
  tagsToIgnore: [],
  noteTagsToIgnore: [],
  foldersToIgnore: [],
  clozePatterns: [],
  baseEase: 250,
  easyBonus: 1.3,
  lapsesIntervalChange: 0.5,
  maxNoteInterval: 36525,
  loadBalance: true,
  usingCustomWeights: false,
  fsrsWeights: [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
  ],
  };
}

export function createSeedSavedTaskQueries(): SavedTaskQuery[] {
  return [];
}

export function createSeedGymCatalog(): GymCatalogExerciseDto[] {
  return [
  {
    id: 'back-squat',
    name: 'Przysiad ze sztangą',
    primaryMuscles: ['Quads', 'Glutes'],
    secondaryMuscles: ['Hamstrings', 'Core'],
    equipment: 'barbell',
    category: 'strength',
    level: 'intermediate',
    instructions: [],
  },
  {
    id: 'bench-press',
    name: 'Wyciskanie leżąc',
    primaryMuscles: ['Chest'],
    secondaryMuscles: ['Triceps', 'Shoulders'],
    equipment: 'barbell',
    category: 'strength',
    level: 'intermediate',
    instructions: [],
  },
  {
    id: 'deadlift',
    name: 'Martwy ciąg',
    primaryMuscles: ['Back', 'Hamstrings'],
    secondaryMuscles: ['Glutes'],
    equipment: 'barbell',
    category: 'strength',
    level: 'intermediate',
    instructions: [],
  },
  {
    id: 'pull-up',
    name: 'Podciąganie',
    primaryMuscles: ['Back'],
    secondaryMuscles: ['Biceps'],
    equipment: 'bodyweight',
    category: 'strength',
    level: 'intermediate',
    instructions: [],
  },
  ];
}

export function createSeedGymPlans(): GymPlanDto[] {
  return [
  {
    pageId: 'page-plan-a',
    title: 'Trening A (FBW)',
    restSeconds: 120,
    exercises: [
      {
        name: 'Przysiad ze sztangą',
        targetSets: 3,
        targetReps: 5,
        suggestedWeight: 102.5,
        progressionStep: 2.5,
      },
      {
        name: 'Wyciskanie leżąc',
        targetSets: 3,
        targetReps: 8,
        suggestedWeight: 72.5,
        progressionStep: 2.5,
      },
    ],
  },
  ];
}

export function createSeedGymWorkouts(): GymWorkoutDto[] {
  return [
  {
    date: '2026-12-05',
    pageId: 'journal-2026-12-05',
    title: 'Trening A (FBW)',
    planName: 'Trening A (FBW)',
    restSeconds: 120,
    exercises: [
      {
        id: 'journal-2026-12-05#L4',
        name: 'Przysiad ze sztangą',
        pageId: 'journal-2026-12-05',
        line: 4,
        done: true,
        rawSummary: '100 kg 3×5',
        sets: [
          { weight: 100, reps: 5, bodyweight: false },
          { weight: 100, reps: 5, bodyweight: false },
          { weight: 100, reps: 5, bodyweight: false },
        ],
        volume: 1500,
        est1rm: 116.7,
        lastWeight: 100,
        lastReps: 5,
        muscles: ['Quads', 'Glutes'],
      },
    ],
    totalSets: 3,
    totalVolume: 1500,
  },
  ];
}

export function createSeedGymWeighIns(): GymWeighInDto[] {
  return [
  {
    date: '2026-12-05',
    weight: 81.4,
    trend: 81.4,
    bodyFatPct: 17.8,
    note: 'rano',
    pageId: 'journal-2026-12-05',
  },
  {
    date: '2026-12-07',
    weight: 81.1,
    trend: 81.3,
    bodyFatPct: 17.6,
    note: 'rano',
    pageId: 'journal-2026-12-07',
  },
];
}

export function createSeedOcclusionImages(): FlashcardOcclusionImage[] {
  return [
  { pageId: 'page-nocny2', image: 'serce.png', imageLine: 4, masks: [] },
  ];
}

export function createSeedDueFlashcards(): FlashcardItem[] {
  return [
  {
    id: 'fc-1',
    deck: 'Nocny 2',
    front: 'Jaka zasada rządzi użyciem koloru koralowego w systemie Nocny 2?',
    back: 'Zasada Jednego Ciepłego Światła: koral oznacza wyłącznie dziś, bieżące miejsce, margines i jedną akcję główną (maks. 10% ekranu).',
    pageId: 'page-nocny2',
    intervalDays: 2,
    reps: 3,
    intervalPreviews: [1, 3, 7, 14],
  },
  {
    id: 'fc-2',
    deck: 'Nocny 2',
    front: 'Jakie trzy rodziny fontów tworzą „Trzy Głosy” typografii Brulionu?',
    back: 'Literata do czytania notatek, Inter do interfejsu i sterowania, JetBrains Mono (z tabular-nums) do liczb, dat, ścieżek i kodu.',
    pageId: 'page-nocny2',
    intervalDays: 4,
    reps: 5,
    intervalPreviews: [1, 3, 7, 14],
  },
  {
    id: 'fc-3',
    deck: 'Rust & Tauri',
    front: 'Jak cienki frontend webowy komunikuje się z backendem Rust w Tauri v2?',
    back: 'Przez typowany kontrakt `invoke("rpc", { method, params })` oraz nasłuchiwanie zdarzeń `brulion:event` — cała logika domenowa zostaje w Rust.',
    pageId: 'page-tauri',
    intervalDays: 1,
    reps: 2,
    intervalPreviews: [1, 3, 7, 14],
  },
  {
    id: 'fc-4',
    deck: 'Typografia',
    front: 'Dlaczego kolumna czytania w notatce ma szerokość 680 px?',
    back: 'Daje około 70–85 znaków w wierszu przy 16 px Literata, co minimalizuje zmęczenie wzroku podczas długiego czytania.',
    pageId: 'page-books',
    intervalDays: 6,
    reps: 4,
    intervalPreviews: [1, 3, 7, 14],
  },
];

}

export const HABITS_TODAY = '2026-12-07';

export const computeHabitStreak = (days: boolean[]): number => {
  if (days.length === 0) return 0;
  let idx = days[days.length - 1] ? days.length - 1 : days.length - 2;
  let streak = 0;
  while (idx >= 0 && days[idx]) {
    streak += 1;
    idx -= 1;
  }
  return streak;
};

/** A seeded habit: the fields the mock varies; `mockHabit` fills in the rest as Rust would. */
type HabitSeed = Pick<
  HabitEntry,
  'id' | 'name' | 'targetPerWeek' | 'completedToday' | 'last14Days' | 'streak'
>;
export const mockHabit = (seed: HabitSeed): HabitEntry => {
  const today = new Date(`${HABITS_TODAY}T00:00:00Z`);
  const completedDates = seed.last14Days.flatMap((done, idx) => {
    if (!done) return [];
    const day = new Date(today);
    day.setUTCDate(today.getUTCDate() - (seed.last14Days.length - 1 - idx));
    return [day.toISOString().slice(0, 10)];
  });
  return {
    ...seed,
    bestStreak: seed.streak,
    completedDates,
    completionRate: Math.round((completedDates.length / 30) * 100),
    completionRate30d: Math.round((completedDates.length / 30) * 100),
    kind: 'boolean',
    scheduleKind: 'timesPerWeek',
    streakUnit: 'weeks',
    skippedDates: [],
    valuesByDate: {},
    weekdays: [],
  };
};

export function createSeedHabits(): HabitEntry[] {
  return (
  [
  {
    id: 'hab-gym',
    name: 'Trening siłowy (Push / Pull / Legs)',
    targetPerWeek: 4,
    completedToday: false,
    last14Days: [
      true,
      false,
      true,
      false,
      true,
      true,
      false,
      true,
      false,
      true,
      false,
      true,
      true,
      false,
    ],
    streak: 2,
  },
  {
    id: 'hab-journal',
    name: 'Poranny przegląd dziennika',
    targetPerWeek: 7,
    completedToday: true,
    last14Days: [
      true,
      true,
      false,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
    ],
    streak: 11,
  },
  {
    id: 'hab-reading',
    name: 'Czytanie 30 min przed snem',
    targetPerWeek: 6,
    completedToday: false,
    last14Days: [
      true,
      true,
      true,
      false,
      true,
      true,
      true,
      false,
      true,
      true,
      true,
      true,
      true,
      false,
    ],
    streak: 5,
  },
  {
    id: 'hab-walk',
    name: 'Spacer 8 000 kroków',
    targetPerWeek: 5,
    completedToday: true,
    last14Days: [
      false,
      true,
      true,
      true,
      false,
      true,
      false,
      true,
      true,
      false,
      true,
      true,
      true,
      true,
    ],
    streak: 4,
  },
  ] satisfies HabitSeed[]
).map((entry) =>
  mockHabit({
    ...entry,
    completedToday: Boolean(entry.last14Days[entry.last14Days.length - 1]),
    streak: computeHabitStreak(entry.last14Days),
  }),
);

}

export const cloneCanvas = (doc: CanvasDocument): CanvasDocument => ({
  id: doc.id,
  title: doc.title,
  nodes: doc.nodes.map((n) => ({ ...n })),
  edges: doc.edges.map((e) => ({ ...e })),
});

export function createSeedCanvases() {
  return new Map<string, CanvasDocument>([
  [
    'canvas-main',
    {
      id: 'canvas-main',
      title: 'Mapa architektury Nocny 2',
      nodes: [
        {
          id: 'cn-1',
          x: 60,
          y: 60,
          width: 240,
          height: 112,
          text: 'Nocny 2 — tokeny powierzchni i żywy margines',
          color: 'accent',
          pageId: 'page-nocny2',
        },
        {
          id: 'cn-2',
          x: 380,
          y: 50,
          width: 250,
          height: 112,
          text: 'Architektura Tauri v2 + RPC brulion-app-shell',
          color: 'link',
          pageId: 'page-tauri',
        },
        {
          id: 'cn-3',
          x: 380,
          y: 230,
          width: 250,
          height: 108,
          text: 'Plan wydania 0.35 — widoki produktywności (M3)',
          color: 'agent',
          pageId: 'page-release',
        },
        {
          id: 'cn-4',
          x: 60,
          y: 235,
          width: 240,
          height: 104,
          text: 'Typografia Literata · Inter · JetBrains Mono',
          color: 'success',
          pageId: 'page-books',
        },
      ],
      edges: [
        { id: 'ce-1', fromNode: 'cn-1', toNode: 'cn-2', label: 'cssVars' },
        { id: 'ce-2', fromNode: 'cn-2', toNode: 'cn-3', label: 'RPC' },
        { id: 'ce-3', fromNode: 'cn-1', toNode: 'cn-4', label: 'Trzy głosy' },
      ],
    },
  ],
]);

}

export function createSeedBases() {
  return new Map<string, string>([
  [
    'Projekty.base',
    'views:\n  - type: table\n    name: Tabela\n    order:\n      - file.name\n      - note.status\n  - type: kanban\n    name: Tablica\n    groupBy: status\n',
  ],
  ]);
}

export function createSeedPropertyTypes() {
  return new Map<string, string>([
  ['status', 'text'],
  ['tags', 'tags'],
  ['priority', 'text'],
  ]);
}

export function createSeedBookmarks(): BookmarkItemDto[] {
  return [
  {
    id: 'bm-group-1',
    kind: 'group',
    title: 'Ważne',
    items: [
      {
        id: 'bm-1',
        kind: 'file',
        title: 'Nocny 2 — założenia',
        path: 'page-nocny2',
      },
    ],
  },
  ];
}

export function createSeedSnippets() {
  return new Map<string, CssSnippetDto>([
  [
    'readable-headers',
    {
      name: 'readable-headers',
      enabled: false,
      css: '.page-title { letter-spacing: -0.02em; }\n',
      source: 'brulion',
    },
  ],
  ]);
}

export function createSeedWorkspaces() {
  return new Map<string, WorkspaceLayoutDto>([
  [
    'Default',
    {
      name: 'Default',
      stateJson: '{"split":false}',
      updatedAt: '2026-12-08 10:00',
    },
  ],
  ]);
}

export function createSeedGraphConfig(): GraphConfigDto {
  return {
  colorGroups: [],
  showTags: false,
  showAttachments: false,
  showOrphans: true,
  showArrows: false,
  centerStrength: 0.45,
  repelStrength: 10,
  linkStrength: 0.8,
  linkDistance: 140,
};
}

export function createSeedConflicts(): ConflictEntry[] {
  return [
  {
    id: 'conf-1',
    path: 'Dziennik/2026-12-07.md',
    localUpdatedAt: '2026-12-07 13:22 (laptop-biuro)',
    remoteUpdatedAt: '2026-12-07 13:19 (telefon)',
    basePreview:
      '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [ ] Sprawdzić połączenie RPC w Tauri v2\n- [ ] Domknąć kontrast etykiet marginesu',
    localPreview:
      '- Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.\n- [ ] Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]] ⏰ 17:30\n- [ ] Domknąć kontrast etykiet marginesu w obu trybach #design',
    remotePreview:
      '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [x] Sprawdzić połączenie RPC w Tauri v2 (przetestowano na Androidzie)\n- [ ] Domknąć kontrast etykiet marginesu\n- Dodać widok fiszek FSRS do szuflady mobilnej',
    baseContent:
      '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [ ] Sprawdzić połączenie RPC w Tauri v2\n- [ ] Domknąć kontrast etykiet marginesu',
    localContent:
      '- Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.\n- [ ] Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]] ⏰ 17:30\n- [ ] Domknąć kontrast etykiet marginesu w obu trybach #design',
    remoteContent:
      '- Poranny przegląd tokenów z [[Nocny 2 — założenia]]\n- [x] Sprawdzić połączenie RPC w Tauri v2 (przetestowano na Androidzie)\n- [ ] Domknąć kontrast etykiet marginesu\n- Dodać widok fiszek FSRS do szuflady mobilnej',
    hunks: [
      {
        kind: 'conflict',
        base: ['- Poranny przegląd tokenów z [[Nocny 2 — założenia]]'],
        local: ['- Poranny przegląd tokenów z [[Nocny 2 — założenia]] i warstw powierzchni.'],
        remote: ['- Poranny przegląd tokenów z [[Nocny 2 — założenia]]'],
      },
      {
        kind: 'conflict',
        base: ['- [ ] Sprawdzić połączenie RPC w Tauri v2'],
        local: ['- [ ] Sprawdzić połączenie RPC w Tauri v2 dla [[Architektura Tauri]] ⏰ 17:30'],
        remote: ['- [x] Sprawdzić połączenie RPC w Tauri v2 (przetestowano na Androidzie)'],
      },
      {
        kind: 'conflict',
        base: ['- [ ] Domknąć kontrast etykiet marginesu'],
        local: ['- [ ] Domknąć kontrast etykiet marginesu w obu trybach #design'],
        remote: [
          '- [ ] Domknąć kontrast etykiet marginesu',
          '- Dodać widok fiszek FSRS do szuflady mobilnej',
        ],
      },
    ],
  },
  {
    id: 'conf-2',
    path: 'Projekty/Architektura Tauri.md',
    localUpdatedAt: '2026-12-07 12:48 (laptop-biuro)',
    remoteUpdatedAt: '2026-12-07 12:41 (telefon)',
    basePreview:
      '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`',
    localPreview:
      '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event`\n- Dodano metody `flashcards.*`, `habits.*`, `canvas.*`, `conflicts.*`',
    remotePreview:
      '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`\n- Dodać fallback WASM dla przeglądarek mobilnych #tauri',
    baseContent:
      '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`',
    localContent:
      '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event`\n- Dodano metody `flashcards.*`, `habits.*`, `canvas.*`, `conflicts.*`',
    remoteContent:
      '## Kontrakt RPC i zdarzeń\n- Frontend wywołuje `invoke("rpc", { method, params })`\n- Dodać fallback WASM dla przeglądarek mobilnych #tauri',
    hunks: [
      {
        kind: 'ok',
        lines: ['## Kontrakt RPC i zdarzeń'],
      },
      {
        kind: 'conflict',
        base: ['- Frontend wywołuje `invoke("rpc", { method, params })`'],
        local: [
          '- Frontend wywołuje `invoke("rpc", { method, params })` i słucha `brulion:event`',
          '- Dodano metody `flashcards.*`, `habits.*`, `canvas.*`, `conflicts.*`',
        ],
        remote: [
          '- Frontend wywołuje `invoke("rpc", { method, params })`',
          '- Dodać fallback WASM dla przeglądarek mobilnych #tauri',
        ],
      },
    ],
  },
];
}
