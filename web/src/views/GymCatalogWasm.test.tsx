import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient } from '@/rpc/client';
import type { GymExerciseItemDto, GymExercisesParams, GymExercisesResult, GymSummaryResult } from '@/rpc';
import { createMockTransport, mockAppSettings } from '@/rpc/transports/mock';
import { createWasmTransport, type WasmBridge } from '@/rpc/transports/wasm';
import { useAppStore } from '@/store/appStore';
import { GymView } from './GymView';

// The browser build's Gym catalog: `gym.exercises` answered by the WASM shell's bridge (here a
// stand-in for `window.__BRULION_WASM__`), not the 16 exercises of `gym.summary`.

const BASE =
  'https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/';

function exercise(over: Partial<GymExerciseItemDto> & { id: string; name: string }): GymExerciseItemDto {
  return {
    namePl: over.name,
    nameEn: over.name,
    aliases: [],
    primaryMuscles: [],
    primaryMuscleLabels: [],
    secondaryMuscles: [],
    secondaryMuscleLabels: [],
    equipment: 'barbell',
    equipmentLabel: 'sztanga',
    category: 'strength',
    categoryLabel: 'siła',
    level: 'beginner',
    levelLabel: 'początkujący',
    instructions: [],
    ...over,
  };
}

const BENCH = exercise({
  id: 'bench-press',
  name: 'Wyciskanie sztangi leżąc',
  nameEn: 'Bench press',
  aliases: ['Ławka'],
  primaryMuscles: ['chest'],
  primaryMuscleLabels: ['klatka piersiowa'],
  instructions: ['Połóż się na ławce.'],
  pictures: [`${BASE}Barbell_Bench_Press_-_Medium_Grip/0.jpg`],
});
const REAR_DELT = exercise({
  id: 'barbell-rear-delt-row',
  name: 'Barbell Rear Delt Row',
  primaryMuscles: ['shoulders'],
  primaryMuscleLabels: ['barki'],
  secondaryMuscleLabels: ['biceps', 'najszersze grzbietu'],
  instructions: ['Stań prosto, trzymając sztangę nachwytem.', 'Ugnij lekko kolana.'],
  pictures: [`${BASE}Barbell_Rear_Delt_Row/0.jpg`, `${BASE}Barbell_Rear_Delt_Row/1.jpg`],
});

const FACETS = {
  muscles: [
    { id: 'shoulders', label: 'barki', count: 129 },
    { id: 'chest', label: 'klatka piersiowa', count: 85 },
  ],
  equipment: [
    { id: 'barbell', label: 'sztanga', count: 170 },
    { id: 'kettlebell', label: 'kettlebell', count: 57 },
  ],
};

/** What the WASM shell answers: the full catalog's total, its facets, the matching page. */
function catalogAnswer(params: GymExercisesParams): GymExercisesResult {
  const query = params.query ?? '';
  let items: GymExerciseItemDto[];
  let total: number;
  if (query === 'lezac') {
    [items, total] = [[BENCH], 1];
  } else if ((params.muscles ?? []).includes('shoulders')) {
    [items, total] = [[REAR_DELT], 129];
  } else if (query === '') {
    [items, total] = [[BENCH, REAR_DELT], 879];
  } else {
    [items, total] = [[], 0];
  }
  return { total, locale: params.locale ?? 'pl', ...FACETS, items };
}

function summary(): GymSummaryResult {
  return {
    today: '2026-12-15',
    unit: 'kg',
    restSeconds: 120,
    todayWorkouts: [],
    recentWorkouts: [],
    plans: [],
    progress: [],
    volume: [],
    weighIns: [],
    catalog: [
      {
        id: 'back-squat',
        name: 'Przysiad ze sztangą',
        primaryMuscles: ['Quads'],
        secondaryMuscles: [],
        equipment: 'barbell',
        category: 'strength',
        level: 'intermediate',
        instructions: [],
      },
    ],
  } as GymSummaryResult;
}

function wasmClient() {
  const mock = createMockTransport({ language: 'pl' });
  const calls: Array<{ method: string; params: Record<string, unknown> }> = [];
  const bridge: WasmBridge = {
    async rpc(method, paramsJson) {
      const params = JSON.parse(paramsJson) as Record<string, unknown>;
      calls.push({ method, params });
      if (method === 'gym.exercises') {
        return JSON.stringify(catalogAnswer(params as GymExercisesParams));
      }
      return JSON.stringify(await mock.call(method as never, params as never));
    },
    subscribe: () => () => {},
  };
  const client = new BrulionClient(createWasmTransport(bridge));
  return { client, calls };
}

describe('GymView catalog in the browser (WASM) build', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  async function renderCatalog() {
    const { client, calls } = wasmClient();
    expect(client.transportKind).toBe('wasm');
    useAppStore.setState(
      {
        client,
        language: 'pl',
        settings: mockAppSettings({ language: 'pl', webPicturesShown: true }),
        vaultPath: '/notes',
        attachments: [],
        extensions: [],
        gymSummary: summary(),
        loadGymSummary: vi.fn().mockResolvedValue(undefined),
      },
      false,
    );
    await act(async () => {
      render(<GymView />);
    });
    fireEvent.click(await screen.findByTestId('gym-tab-catalog'));
    return calls;
  }

  const catalogCalls = (calls: Array<{ method: string; params: Record<string, unknown> }>) =>
    calls.filter((c) => c.method === 'gym.exercises').map((c) => c.params);

  it('lists the full catalog from gym.exercises with its instructions and photos', async () => {
    const calls = await renderCatalog();
    // An exercise of the full catalog only, not one of `gym.summary`'s.
    const row = await screen.findByTestId('gym-catalog-row-barbell-rear-delt-row');
    expect(screen.queryByTestId('gym-catalog-row-back-squat')).toBeNull();
    expect(catalogCalls(calls)[0]).toEqual({
      muscles: [],
      equipment: [],
      locale: 'pl',
      limit: 50,
    });
    // Labels in the view's language; the start frame as the row's thumbnail.
    expect(row).toHaveTextContent('barki · sztanga · początkujący');
    expect(row.querySelector('.gym-media-thumb img')).toHaveAttribute(
      'src',
      `${BASE}Barbell_Rear_Delt_Row/0.jpg`,
    );
    fireEvent.click(screen.getByTestId('gym-catalog-row-btn-barbell-rear-delt-row'));
    const detail = await screen.findByTestId('gym-catalog-detail-barbell-rear-delt-row');
    expect(within(detail).getByText('Stań prosto, trzymając sztangę nachwytem.')).toBeInTheDocument();
    expect(within(detail).getByText('Ugnij lekko kolana.')).toBeInTheDocument();
    expect(within(detail).getByText('najszersze grzbietu')).toBeInTheDocument();
    // 879 exercises, 2 shown: more can be loaded, through the shell.
    fireEvent.click(screen.getByTestId('gym-catalog-more'));
    await waitFor(() => expect(catalogCalls(calls).at(-1)?.limit).toBe(100));
  });

  it('keeps what the shell found for a query without diacritics', async () => {
    const calls = await renderCatalog();
    await screen.findByTestId('gym-catalog-row-barbell-rear-delt-row');
    fireEvent.change(screen.getByTestId('gym-catalog-search'), { target: { value: ' lezac ' } });
    // "Wyciskanie sztangi leżąc" does not contain "lezac": the view must not drop it again.
    const bench = await screen.findByTestId('gym-catalog-row-bench-press');
    expect(bench).toHaveTextContent('Wyciskanie sztangi leżąc');
    expect(screen.queryByTestId('gym-catalog-row-barbell-rear-delt-row')).toBeNull();
    expect(catalogCalls(calls).at(-1)).toMatchObject({ query: 'lezac', locale: 'pl' });
    expect(screen.queryByTestId('gym-catalog-more')).toBeNull();
  });

  it('filters by the full catalog’s muscle groups and equipment in the shell', async () => {
    const calls = await renderCatalog();
    await screen.findByTestId('gym-catalog-row-bench-press');
    const shoulders = screen.getByTestId('gym-catalog-muscle-shoulders');
    expect(shoulders).toHaveTextContent('barki');
    expect(screen.getByTestId('gym-catalog-equipment-kettlebell')).toBeInTheDocument();
    fireEvent.click(shoulders);
    await waitFor(() =>
      expect(screen.queryByTestId('gym-catalog-row-bench-press')).toBeNull(),
    );
    expect(screen.getByTestId('gym-catalog-row-barbell-rear-delt-row')).toBeInTheDocument();
    expect(catalogCalls(calls).at(-1)).toMatchObject({ muscles: ['shoulders'], equipment: [] });
    fireEvent.click(screen.getByTestId('gym-catalog-equipment-kettlebell'));
    await waitFor(() =>
      expect(catalogCalls(calls).at(-1)).toMatchObject({
        muscles: ['shoulders'],
        equipment: ['kettlebell'],
      }),
    );
  });

  it('falls back to gym.summary’s exercises when gym.exercises fails', async () => {
    const { client } = wasmClient();
    vi.spyOn(client, 'call').mockImplementation(((method: string) =>
      method === 'gym.exercises'
        ? Promise.reject(new Error('older shell'))
        : Promise.resolve(null)) as never);
    useAppStore.setState(
      {
        client,
        language: 'pl',
        settings: mockAppSettings({ language: 'pl' }),
        vaultPath: '/notes',
        attachments: [],
        extensions: [],
        gymSummary: summary(),
        loadGymSummary: vi.fn().mockResolvedValue(undefined),
      },
      false,
    );
    await act(async () => {
      render(<GymView />);
    });
    fireEvent.click(await screen.findByTestId('gym-tab-catalog'));
    expect(await screen.findByTestId('gym-catalog-row-back-squat')).toBeInTheDocument();
  });
});
