import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  gymPhotoCacheClear,
  gymPhotoCacheResolve,
  gymPhotoCacheStatus,
  resetGymPhotoCacheMemory,
  safePinnedExercisePhotoUrl,
  type BrulionClient,
  type GymMediaDto,
  type GymSummaryResult,
} from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import {
  findExerciseNoteMedia,
  foldName,
  GYM_MEDIA_ANIMATION_MS,
  safeHttpsUrl,
  safeNotebookPath,
} from './GymExerciseMedia';
import { GymView } from './GymView';
import { SettingsEditorSection } from './SettingsEditorSection';

const BASE =
  'https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/';
const START = `${BASE}Barbell_Squat/0.jpg`;
const END = `${BASE}Barbell_Squat/1.jpg`;

const NOTE_MEDIA: GymMediaDto[] = [
  { kind: 'video', src: 'assets/przysiad-bok.webm', remote: false, missing: false, label: 'przysiad-bok.webm' },
  { kind: 'link', src: 'https://youtu.be/abc', remote: true, missing: false, label: 'youtu.be' },
  { kind: 'image', src: 'Ćwiczenia/łydki.jpg', remote: false, missing: false, label: 'łydki.jpg' },
  { kind: 'video', src: 'brak.webm', remote: false, missing: true, label: 'brak.webm' },
  // Never produced by the backend; the view refuses them all the same.
  { kind: 'link', src: 'javascript:alert(1)', remote: true, missing: false, label: 'evil' },
  { kind: 'video', src: '../poza.mp4', remote: false, missing: false, label: 'poza.mp4' },
];

function summary(): GymSummaryResult {
  return {
    today: '2026-12-14',
    unit: 'kg',
    restSeconds: 120,
    todayWorkouts: [
      {
        date: '2026-12-14',
        pageId: 'journals/2026-12-14.md',
        title: 'Trening A',
        restSeconds: 120,
        totalSets: 6,
        totalVolume: 1500,
        exercises: [
          {
            id: 'ex-squat',
            name: 'Przysiad',
            pageId: 'journals/2026-12-14.md',
            line: 1,
            done: false,
            rawSummary: '100 kg 3×5',
            sets: [{ weight: 100, reps: 5, bodyweight: false }],
            volume: 1500,
            muscles: ['quadriceps'],
            catalogId: 'back-squat',
            pictures: [START, END],
            media: NOTE_MEDIA,
          },
          {
            id: 'ex-beret',
            name: 'Rzut beretem',
            pageId: 'journals/2026-12-14.md',
            line: 2,
            done: false,
            rawSummary: '3×5',
            sets: [{ reps: 5, bodyweight: false }],
            volume: 0,
            muscles: ['Other'],
          },
        ],
      },
    ],
    recentWorkouts: [],
    plans: [],
    progress: [],
    volume: [],
    weighIns: [],
    catalog: [
      {
        id: 'back-squat',
        name: 'Przysiad ze sztangą',
        primaryMuscles: ['quadriceps'],
        secondaryMuscles: [],
        equipment: 'barbell',
        category: 'strength',
        level: 'beginner',
        instructions: ['Stań prosto.'],
        pictures: [START, END],
        media: NOTE_MEDIA,
      },
      {
        id: 'plank',
        name: 'Deska',
        primaryMuscles: ['abdominals'],
        secondaryMuscles: [],
        equipment: 'body-only',
        category: 'strength',
        level: 'beginner',
        instructions: [],
      },
    ],
  } as GymSummaryResult;
}

describe('GymExerciseMedia helpers', () => {
  it('accepts https and notebook paths only', () => {
    expect(safeHttpsUrl(START)).toBe(START);
    for (const bad of ['javascript:alert(1)', 'data:image/png;base64,AA', 'http://x.example/a.png', 'https://u:p@x.example/a.png', '', 'not a url']) {
      expect(safeHttpsUrl(bad)).toBeNull();
    }
    expect(safeNotebookPath('Ćwiczenia/łydki.jpg')).toBe('Ćwiczenia/łydki.jpg');
    for (const bad of ['../poza.mp4', 'a/../../b.mp4', '/etc/x.png', 'C:\\x.mp4', 'file:///x.mp4', '~/x.mp4', '']) {
      expect(safeNotebookPath(bad)).toBeNull();
    }
  });

  it('accepts pinned free-exercise-db https frame URLs only', () => {
    expect(safePinnedExercisePhotoUrl(START)).toBe(START);
    expect(safePinnedExercisePhotoUrl(END)).toBe(END);
    for (const bad of [
      'http://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/Barbell_Squat/0.jpg',
      'https://raw.githubusercontent.com/yuhonas/free-exercise-db/main/exercises/Barbell_Squat/0.jpg',
      'https://example.com/Barbell_Squat/0.jpg',
      `${BASE}../Barbell_Squat/0.jpg`,
      `${BASE}Barbell_Squat/0.jpg?raw=1`,
      `${BASE}Barbell_Squat/0.jpg#top`,
      `${BASE}Barbell_Squat/8.jpg`,
      `${BASE}Barbell_Squat/0.png`,
      `${BASE}Barbell_Squat%2F0.jpg`,
    ]) {
      expect(safePinnedExercisePhotoUrl(bad)).toBeNull();
    }
  });

  it('finds an exercise note by name, alias or catalog id, ignoring case and diacritics', () => {
    expect(foldName('  PRZYSIAD  ze  Sztangą ')).toBe('przysiad ze sztanga');
    expect(foldName('Łydki ąćęłńóśźż')).toBe('lydki acelnoszz');
    const notes = [
      { name: 'Wznosy łydek', aliases: ['Łydki'], media: [NOTE_MEDIA[0]!] },
      { name: 'Moja notatka', catalogId: 'back-squat', media: [NOTE_MEDIA[2]!] },
    ];
    expect(findExerciseNoteMedia(notes, ['WZNOSY LYDEK'])).toEqual([NOTE_MEDIA[0]]);
    expect(findExerciseNoteMedia(notes, ['łydki'])).toEqual([NOTE_MEDIA[0]]);
    expect(findExerciseNoteMedia(notes, ['Back squat'], 'back-squat')).toEqual([NOTE_MEDIA[2]]);
    expect(findExerciseNoteMedia(notes, ['Rzut beretem'], 'nie-ma')).toEqual([]);
    expect(findExerciseNoteMedia(undefined, ['x'])).toEqual([]);
  });
});

async function renderGym() {
  await act(async () => {
    render(<GymView />);
  });
}

describe('GymView exercise photos and videos', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState(
      {
        language: 'en',
        // The gallery tests below are about showing web photos, so the user turned them on.
        settings: mockAppSettings({ language: 'en', webPicturesShown: true }),
        vaultPath: '/notes',
        attachments: [],
        extensions: [],
        gymSummary: summary(),
        loadGymSummary: vi.fn().mockResolvedValue(undefined),
      },
      false,
    );
  });

  afterEach(() => {
    resetGymPhotoCacheMemory();
    useAppStore.setState(initialState, true);
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  async function openCatalogDetail() {
    await renderGym();
    fireEvent.click(await screen.findByTestId('gym-tab-catalog'));
    fireEvent.click(await screen.findByTestId('gym-catalog-row-btn-back-squat'));
    return screen.findByTestId('gym-catalog-media-back-squat');
  }

  it('shows the catalog start frame, toggles to the end frame and opens the lightbox', async () => {
    const gallery = await openCatalogDetail();
    const img = within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img');
    expect(img).toHaveAttribute('src', START);
    expect(img).toHaveAttribute('alt', 'Przysiad ze sztangą: Start');
    expect(img).toHaveAttribute('loading', 'lazy');

    fireEvent.click(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-1'));
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img')).toHaveAttribute(
      'src',
      END,
    );

    fireEvent.click(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-open'));
    const box = await screen.findByTestId('gym-catalog-media-back-squat-lightbox');
    expect(within(box).getByTestId('gym-catalog-media-back-squat-lightbox-img')).toHaveAttribute(
      'src',
      END,
    );
    expect(screen.getByRole('dialog')).toHaveAttribute('aria-label', 'Photo of Przysiad ze sztangą');
    // Frames and the note's photo: next wraps through all three.
    fireEvent.click(within(box).getByTestId('gym-catalog-media-back-squat-lightbox-next'));
    expect(within(box).getByTestId('gym-catalog-media-back-squat-lightbox-img')).toHaveAttribute(
      'src',
      '/Ćwiczenia/łydki.jpg',
    );
    expect(box).toHaveTextContent('3 / 3');
    fireEvent.click(within(box).getByTestId('gym-catalog-media-back-squat-lightbox-close'));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('animates the start ↔ end preview while asked to', async () => {
    const gallery = await openCatalogDetail();
    vi.useFakeTimers();
    const animate = within(gallery).getByTestId('gym-catalog-media-back-squat-animate');
    expect(animate).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(animate);
    expect(animate).toHaveAttribute('aria-pressed', 'true');
    const frameSrc = () =>
      within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img').getAttribute('src');
    expect(frameSrc()).toBe(START);
    act(() => {
      vi.advanceTimersByTime(GYM_MEDIA_ANIMATION_MS);
    });
    expect(frameSrc()).toBe(END);
    act(() => {
      vi.advanceTimersByTime(GYM_MEDIA_ANIMATION_MS);
    });
    expect(frameSrc()).toBe(START);
    fireEvent.click(animate);
    act(() => {
      vi.advanceTimersByTime(GYM_MEDIA_ANIMATION_MS * 3);
    });
    expect(frameSrc()).toBe(START);
  });

  it('falls back to a quiet tile when a photo cannot load (offline or missing)', async () => {
    const gallery = await openCatalogDetail();
    fireEvent.error(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img'));
    const fallback = within(gallery).getByTestId('gym-catalog-media-back-squat-fallback');
    expect(fallback).toHaveTextContent('Photo unavailable — offline or missing');
    // The end frame still loads.
    fireEvent.click(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-1'));
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img')).toHaveAttribute(
      'src',
      END,
    );
    fireEvent.error(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img'));
    // Both gone: no frame toggle left, only the tile.
    expect(within(gallery).queryByTestId('gym-catalog-media-back-squat-frame-0')).toBeNull();
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-fallback')).toBeInTheDocument();
  });

  it("renders the exercise note's videos, photos, links and missing files safely", async () => {
    const opened = vi.spyOn(window, 'open').mockImplementation(() => null);
    const gallery = await openCatalogDetail();
    const note = within(gallery).getByTestId('gym-catalog-media-back-squat-note');
    expect(note).toHaveTextContent('From the exercise note');

    // A video is a tile until asked for: no player (and nothing read) before Play.
    const tile = within(note).getByTestId('gym-catalog-media-back-squat-video-0');
    expect(tile.tagName).toBe('BUTTON');
    expect(tile).toHaveAttribute('aria-label', 'Play video: przysiad-bok.webm');
    expect(note.querySelector('video')).toBeNull();
    fireEvent.click(tile);
    const video = within(note).getByTestId('gym-catalog-media-back-squat-video-player-0');
    expect(video.tagName).toBe('VIDEO');
    expect(video).toHaveAttribute('src', '/assets/przysiad-bok.webm');
    expect(video).toHaveAttribute('controls');
    expect(video).toHaveAttribute('aria-label', 'Video: przysiad-bok.webm');

    const photo = within(note).getByTestId('gym-catalog-media-back-squat-image-2');
    expect(photo.querySelector('img')).toHaveAttribute('src', '/Ćwiczenia/łydki.jpg');

    expect(within(note).getByTestId('gym-catalog-media-back-squat-missing-3')).toHaveTextContent(
      'Missing file: brak.webm',
    );

    const link = within(note).getByTestId('gym-catalog-media-back-squat-link-1');
    expect(link).toHaveTextContent('Open video: youtu.be');
    fireEvent.click(link);
    await waitFor(() => expect(opened).toHaveBeenCalled());
    expect(String(opened.mock.calls[0]?.[0])).toBe('https://youtu.be/abc');

    // The unsafe link and the path out of the notebook render as nothing clickable.
    expect(note.innerHTML).not.toContain('javascript');
    expect(note.innerHTML).not.toContain('poza.mp4');
    expect(within(note).queryAllByRole('link')).toHaveLength(0);

    // A video that cannot play says so instead of a broken player.
    fireEvent.error(video);
    expect(
      within(note).getByTestId('gym-catalog-media-back-squat-video-failed-0'),
    ).toHaveTextContent("This video can’t be played here · przysiad-bok.webm");
  });

  it('shows a small start-frame thumbnail on catalog rows that have photos', async () => {
    await renderGym();
    fireEvent.click(await screen.findByTestId('gym-tab-catalog'));
    const squatRow = await screen.findByTestId('gym-catalog-row-back-squat');
    expect(squatRow.querySelector('.gym-media-thumb img')).toHaveAttribute('src', START);
    const plankRow = screen.getByTestId('gym-catalog-row-plank');
    expect(plankRow.querySelector('.gym-media-thumb')).toBeNull();
    // A detail without any media has no gallery.
    fireEvent.click(screen.getByTestId('gym-catalog-row-btn-plank'));
    await screen.findByTestId('gym-catalog-detail-plank');
    expect(screen.queryByTestId('gym-catalog-media-plank')).toBeNull();
  });

  it('waits for consent before loading web photos when web pictures are off', async () => {
    useAppStore.setState({
      settings: { ...useAppStore.getState().settings, webPicturesShown: false } as never,
    });
    const gallery = await openCatalogDetail();
    expect(within(gallery).queryByTestId('gym-catalog-media-back-squat-frame-img')).toBeNull();
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-web-off')).toHaveTextContent(
      'Pictures from the web are off.',
    );
    // Notebook files are not from the web: they still show.
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-video-0')).toBeInTheDocument();
    fireEvent.click(within(gallery).getByTestId('gym-catalog-media-back-squat-web-load'));
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img')).toHaveAttribute(
      'src',
      START,
    );
  });

  it('keeps web photos and thumbnails back while settings have not loaded', async () => {
    useAppStore.setState({ settings: null });
    await renderGym();
    fireEvent.click(await screen.findByTestId('gym-tab-catalog'));
    // No start-frame thumbnail is fetched for the catalog row.
    const squatRow = await screen.findByTestId('gym-catalog-row-back-squat');
    expect(squatRow.querySelector('.gym-media-thumb img')).toBeNull();
    fireEvent.click(screen.getByTestId('gym-catalog-row-btn-back-squat'));
    const gallery = await screen.findByTestId('gym-catalog-media-back-squat');
    expect(within(gallery).queryByTestId('gym-catalog-media-back-squat-frame-img')).toBeNull();
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-web-off')).toHaveTextContent(
      'Pictures from the web are off.',
    );
    expect(document.querySelector(`img[src^="${BASE}"]`)).toBeNull();
  });

  it('keeps web photos back with the default settings of a fresh profile', async () => {
    useAppStore.setState({ settings: mockAppSettings({ language: 'en' }) });
    const gallery = await openCatalogDetail();
    expect(within(gallery).queryByTestId('gym-catalog-media-back-squat-frame-img')).toBeNull();
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-web-off')).toBeInTheDocument();
    expect(document.querySelector(`img[src^="${BASE}"]`)).toBeNull();
  });

  it('gives active workout rows a compact photos-and-videos toggle', async () => {
    await renderGym();
    const toggle = await screen.findByTestId('gym-exercise-media-toggle-ex-squat');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(toggle).toHaveAttribute('aria-label', 'Show photos and videos of Przysiad');
    expect(screen.queryByTestId('gym-exercise-media-ex-squat')).toBeNull();
    // An exercise with no photos or videos has no toggle.
    expect(screen.queryByTestId('gym-exercise-media-toggle-ex-beret')).toBeNull();

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(toggle).toHaveAttribute('aria-label', 'Hide photos and videos of Przysiad');
    const panel = screen.getByTestId('gym-exercise-media-ex-squat');
    const gallery = within(panel).getByTestId('gym-exercise-media-ex-squat-gallery');
    expect(gallery).toHaveClass('gym-media--compact');
    expect(within(gallery).getByTestId('gym-exercise-media-ex-squat-gallery-frame-img')).toHaveAttribute(
      'src',
      START,
    );
    expect(within(gallery).getByTestId('gym-exercise-media-ex-squat-gallery-video-0')).toHaveTextContent(
      'przysiad-bok.webm',
    );
    // The sets stay where they were.
    expect(screen.getByTestId('gym-set-ex-squat-1')).toBeInTheDocument();

    fireEvent.click(toggle);
    expect(screen.queryByTestId('gym-exercise-media-ex-squat')).toBeNull();
  });

  it('serves cached exercise photos offline via the Tauri asset protocol and rejects unpinned URLs', async () => {
    const cachedStartPath = '/home/user/.local/share/Brulion/Brulion/vaults/gym-photos/start.jpg';
    const cachedEndPath = '/home/user/.local/share/Brulion/Brulion/vaults/gym-photos/end.jpg';
    const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'gym_photo_cache_resolve') {
        if (args?.url === START) {
          return { cached: true, filePath: cachedStartPath, fromCache: true, sizeBytes: 1024 };
        }
        if (args?.url === END) {
          return { cached: true, filePath: cachedEndPath, fromCache: true, sizeBytes: 1536 };
        }
        return { cached: false, fromCache: false, sizeBytes: 0, error: 'offline' };
      }
      if (cmd === 'gym_photo_cache_status') {
        return { count: 2, totalBytes: 2560, maxBytes: 100 * 1024 * 1024, cacheDir: '/cache' };
      }
      return undefined;
    });
    const convertFileSrc = vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`);
    const prevTauri = (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc,
    };
    try {
      const gallery = await openCatalogDetail();
      await waitFor(() => {
        expect(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img')).toHaveAttribute(
          'src',
          `asset://localhost/${encodeURIComponent(cachedStartPath)}`,
        );
      });
      expect(invoke).toHaveBeenCalledWith(
        'gym_photo_cache_resolve',
        { url: START, allowNetwork: true },
        undefined,
      );

      // Opening the lightbox uses the cached asset:// URL too (not raw https://).
      fireEvent.click(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-open'));
      const box = await screen.findByTestId('gym-catalog-media-back-squat-lightbox');
      expect(within(box).getByTestId('gym-catalog-media-back-squat-lightbox-img')).toHaveAttribute(
        'src',
        `asset://localhost/${encodeURIComponent(cachedStartPath)}`,
      );
      fireEvent.click(within(box).getByTestId('gym-catalog-media-back-squat-lightbox-close'));
    } finally {
      if (prevTauri === undefined) {
        delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
      } else {
        (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = prevTauri;
      }
    }
  });

  it('serves cached exercise photos offline from browser Cache Storage when fetch fails', async () => {
    // Minimal valid 1×1 PNG (67 bytes, has PNG signature, IHDR, IEND).
    const pngBytes = Uint8Array.from(
      atob(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
      ),
      (c) => c.charCodeAt(0),
    );
    const entries = new Map<string, Response>([
      [
        START,
        new Response(pngBytes, {
          status: 200,
          headers: {
            'Content-Type': 'image/png',
            'X-Brulion-Size': String(pngBytes.byteLength),
            'X-Brulion-Used': String(Date.now()),
          },
        }),
      ],
    ]);
    const fakeCache = {
      match: vi.fn(async (req: string | Request) => {
        const key = typeof req === 'string' ? req : req.url;
        const found = entries.get(key);
        return found ? found.clone() : undefined;
      }),
      put: vi.fn(async (req: string | Request, res: Response) => {
        const key = typeof req === 'string' ? req : req.url;
        entries.set(key, res.clone());
      }),
      delete: vi.fn(async (req: string | Request) => {
        const key = typeof req === 'string' ? req : req.url;
        return entries.delete(key);
      }),
      keys: vi.fn(async () => Array.from(entries.keys()).map((url) => ({ url }) as Request)),
    };
    const fakeCaches = {
      open: vi.fn(async () => fakeCache),
      delete: vi.fn(async () => {
        entries.clear();
        return true;
      }),
      has: vi.fn(async () => entries.size > 0),
    };
    const prevCaches = (globalThis as { caches?: unknown }).caches;
    const prevFetch = globalThis.fetch;
    const prevCreateObjectUrl = URL.createObjectURL;
    const prevRevokeObjectUrl = URL.revokeObjectURL;
    Object.defineProperty(globalThis, 'caches', {
      value: fakeCaches,
      configurable: true,
      writable: true,
    });
    const fetchSpy = vi.fn(async () => {
      throw new TypeError('offline');
    });
    globalThis.fetch = fetchSpy as unknown as typeof fetch;
    URL.createObjectURL = vi.fn(() => 'blob:https://brulion.local/cached-start');
    URL.revokeObjectURL = vi.fn();

    try {
      const gallery = await openCatalogDetail();
      await waitFor(() => {
        expect(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img')).toHaveAttribute(
          'src',
          'blob:https://brulion.local/cached-start',
        );
      });
      // START was served directly from Cache Storage without calling fetch for START.
      expect(fetchSpy).not.toHaveBeenCalledWith(START, expect.anything());
    } finally {
      if (prevCaches === undefined) {
        delete (globalThis as { caches?: unknown }).caches;
      } else {
        Object.defineProperty(globalThis, 'caches', {
          value: prevCaches,
          configurable: true,
          writable: true,
        });
      }
      globalThis.fetch = prevFetch;
      URL.createObjectURL = prevCreateObjectUrl;
      URL.revokeObjectURL = prevRevokeObjectUrl;
    }
  });

  it('shows cached exercise photo stats in Settings → Editor and clears the cache', async () => {
    let cachedCount = 2;
    let cachedBytes = 64 * 1024;
    const invoke = vi.fn(async (cmd: string) => {
      if (cmd === 'gym_photo_cache_status') {
        return {
          count: cachedCount,
          totalBytes: cachedBytes,
          maxBytes: 100 * 1024 * 1024,
          cacheDir: '/device/vaults/gym-photos',
        };
      }
      if (cmd === 'gym_photo_cache_clear') {
        const removedFiles = cachedCount;
        const freedBytes = cachedBytes;
        cachedCount = 0;
        cachedBytes = 0;
        return { removedFiles, freedBytes };
      }
      return undefined;
    });
    const prevTauri = (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: (p: string) => `asset://localhost/${encodeURIComponent(p)}`,
    };
    const fakeClient = {
      call: vi.fn(() => Promise.resolve({ enabled: false, languages: ['en'], dictionaryWords: [] })),
      on: vi.fn(() => () => {}),
      dispose: vi.fn(),
    } as unknown as BrulionClient;
    useAppStore.setState({ client: fakeClient });

    try {
      await act(async () => {
        render(<SettingsEditorSection />);
      });
      const status = await screen.findByTestId('settings-gym-photo-cache-status');
      await waitFor(() => {
        expect(status.textContent).toMatch(/2/);
      });
      const clearBtn = screen.getByTestId('settings-gym-photo-cache-clear');
      expect(clearBtn).not.toBeDisabled();
      await act(async () => {
        fireEvent.click(clearBtn);
      });
      await waitFor(() => {
        expect(invoke).toHaveBeenCalledWith('gym_photo_cache_clear', {}, undefined);
      });
      await waitFor(() => {
        expect(clearBtn).toBeDisabled();
        expect(status).toHaveTextContent('Cached exercise photos cleared.');
      });
    } finally {
      if (prevTauri === undefined) {
        delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
      } else {
        (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = prevTauri;
      }
    }
  });

  it('enforces pinned URLs, corrupt-entry cleanup, LRU eviction, and clear in browser Cache Storage', async () => {
    const pngBytes = Uint8Array.from(
      atob(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
      ),
      (c) => c.charCodeAt(0),
    );
    const entries = new Map<string, Response>();
    const fakeCache = {
      match: vi.fn(async (req: string | Request) => {
        const key = typeof req === 'string' ? req : req.url;
        const found = entries.get(key);
        return found ? found.clone() : undefined;
      }),
      put: vi.fn(async (req: string | Request, res: Response) => {
        const key = typeof req === 'string' ? req : req.url;
        entries.set(key, res.clone());
      }),
      delete: vi.fn(async (req: string | Request) => {
        const key = typeof req === 'string' ? req : req.url;
        return entries.delete(key);
      }),
      keys: vi.fn(async () => Array.from(entries.keys()).map((url) => ({ url }) as Request)),
    };
    const fakeCaches = {
      open: vi.fn(async () => fakeCache),
      delete: vi.fn(async () => {
        entries.clear();
        return true;
      }),
      has: vi.fn(async () => entries.size > 0),
    };
    const prevCaches = (globalThis as { caches?: unknown }).caches;
    const prevFetch = globalThis.fetch;
    const prevCreateObjectUrl = URL.createObjectURL;
    const prevRevokeObjectUrl = URL.revokeObjectURL;
    Object.defineProperty(globalThis, 'caches', {
      value: fakeCaches,
      configurable: true,
      writable: true,
    });
    let seq = 0;
    URL.createObjectURL = vi.fn(() => `blob:https://brulion.local/photo-${++seq}`);
    URL.revokeObjectURL = vi.fn();
    globalThis.fetch = vi.fn(async () => new Response(pngBytes, { status: 200 })) as unknown as typeof fetch;

    try {
      // Unpinned URL is rejected before touching cache or network.
      const rejected = await gymPhotoCacheResolve('https://example.com/evil.jpg', true);
      expect(rejected.ok).toBe(false);
      expect(globalThis.fetch).not.toHaveBeenCalled();

      // Corrupt entry in Cache Storage is ignored and deleted; offline probe returns not ok.
      entries.set(
        START,
        new Response('<html>corrupt</html>', {
          status: 200,
          headers: { 'Content-Type': 'text/html' },
        }),
      );
      const corruptMiss = await gymPhotoCacheResolve(START, false);
      expect(corruptMiss.ok).toBe(false);
      expect(entries.has(START)).toBe(false);

      // Online fetch caches START and END; small cap (100 bytes) evicts START when END (67 bytes) is stored.
      const res0 = await gymPhotoCacheResolve(START, true, 100);
      expect(res0.ok).toBe(true);
      expect(res0.fromCache).toBe(false);
      expect(entries.has(START)).toBe(true);

      const res1 = await gymPhotoCacheResolve(END, true, 100);
      expect(res1.ok).toBe(true);
      expect(entries.has(END)).toBe(true);
      expect(entries.has(START)).toBe(false);

      const stat = await gymPhotoCacheStatus();
      expect(stat.count).toBe(1);
      expect(stat.totalBytes).toBe(pngBytes.byteLength);

      const cleared = await gymPhotoCacheClear();
      expect(cleared.removedFiles).toBe(1);
      expect(cleared.freedBytes).toBe(pngBytes.byteLength);
      expect((await gymPhotoCacheStatus()).count).toBe(0);
    } finally {
      if (prevCaches === undefined) {
        delete (globalThis as { caches?: unknown }).caches;
      } else {
        Object.defineProperty(globalThis, 'caches', {
          value: prevCaches,
          configurable: true,
          writable: true,
        });
      }
      globalThis.fetch = prevFetch;
      URL.createObjectURL = prevCreateObjectUrl;
      URL.revokeObjectURL = prevRevokeObjectUrl;
    }
  });

  it('requires explicit consent for private-network remote note images even when webPicturesShown is on', async () => {
    const privateImg = 'https://192.168.1.5/ex.png';
    const localHostImg = 'https://localhost:8443/łydki.png';
    const publicImg = 'https://cdn.example.org/public-ex.png';
    const httpPrivateImg = 'http://192.168.1.5/http-ex.png';
    const remoteVideo = 'https://192.168.1.5/demo.mp4';

    const s = summary();
    s.catalog[0]!.media = [
      { kind: 'image', src: privateImg, remote: true, missing: false, label: '192.168.1.5' },
      { kind: 'image', src: localHostImg, remote: true, missing: false, label: 'localhost' },
      { kind: 'image', src: publicImg, remote: true, missing: false, label: 'cdn.example.org' },
      { kind: 'image', src: httpPrivateImg, remote: true, missing: false, label: 'http-ex.png' },
      { kind: 'video', src: remoteVideo, remote: true, missing: false, label: 'demo.mp4' },
    ];
    useAppStore.setState({ gymSummary: s, settings: mockAppSettings({ language: 'en', webPicturesShown: true }) });

    const gallery = await openCatalogDetail();
    const note = within(gallery).getByTestId('gym-catalog-media-back-squat-note');

    // Public note image renders immediately when webPicturesShown is on.
    const pubImgEl = within(note).getByTestId('gym-catalog-media-back-squat-image-2').querySelector('img');
    expect(pubImgEl).toHaveAttribute('src', publicImg);
    expect(pubImgEl).toHaveAttribute('referrerpolicy', 'no-referrer');

    // Private-network HTTPS note images must NOT render <img> until explicit Show.
    expect(note.querySelector(`img[src="${privateImg}"]`)).toBeNull();
    expect(note.querySelector(`img[src="${localHostImg}"]`)).toBeNull();
    expect(note.querySelector(`img[src="${httpPrivateImg}"]`)).toBeNull();
    expect(note.querySelector('video')).toBeNull();

    const gate0 = within(note).getByTestId('gym-catalog-media-back-squat-image-gate-0');
    expect(gate0).toHaveAttribute('data-private-host', 'true');
    expect(gate0).toHaveTextContent('Picture from 192.168.1.5 (private network)');
    const gate1 = within(note).getByTestId('gym-catalog-media-back-squat-image-gate-1');
    expect(gate1).toHaveTextContent('Picture from localhost:8443 (private network)');

    // Clicking Show on the first private image reveals only that one, with no-referrer.
    fireEvent.click(within(note).getByTestId('gym-catalog-media-back-squat-image-show-0'));
    const shownPrivate = within(note).getByTestId('gym-catalog-media-back-squat-image-0').querySelector('img');
    expect(shownPrivate).toHaveAttribute('src', privateImg);
    expect(shownPrivate).toHaveAttribute('referrerpolicy', 'no-referrer');
    expect(note.querySelector(`img[src="${localHostImg}"]`)).toBeNull();
    expect(within(note).getByTestId('gym-catalog-media-back-squat-image-gate-1')).toBeInTheDocument();
  });

  it('does not auto-load private-network note images when clicking Load photos for public frames', async () => {
    const privateImg = 'https://192.168.1.5/ex.png';
    const publicImg = 'https://cdn.example.org/public-ex.png';
    const s = summary();
    s.catalog[0]!.media = [
      { kind: 'image', src: privateImg, remote: true, missing: false, label: '192.168.1.5' },
      { kind: 'image', src: publicImg, remote: true, missing: false, label: 'cdn.example.org' },
    ];
    useAppStore.setState({ gymSummary: s, settings: mockAppSettings({ language: 'en', webPicturesShown: false }) });

    const gallery = await openCatalogDetail();
    fireEvent.click(within(gallery).getByTestId('gym-catalog-media-back-squat-web-load'));

    // Public frames & public note image load, private-network image still waits.
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-frame-img')).toHaveAttribute('src', START);
    expect(gallery.querySelector(`img[src="${publicImg}"]`)).not.toBeNull();
    expect(gallery.querySelector(`img[src="${privateImg}"]`)).toBeNull();
    expect(within(gallery).getByTestId('gym-catalog-media-back-squat-image-gate-0')).toBeInTheDocument();
  });
});
