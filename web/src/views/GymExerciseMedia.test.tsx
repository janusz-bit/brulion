import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GymMediaDto, GymSummaryResult } from '@/rpc';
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
});
