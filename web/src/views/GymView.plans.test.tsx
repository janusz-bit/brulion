import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GymSummaryResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { GymView } from './GymView';

function buildSummary(): GymSummaryResult {
  return {
    today: '2026-12-17',
    unit: 'kg',
    restSeconds: 120,
    todayWorkouts: [],
    recentWorkouts: [],
    plans: [
      {
        pageId: 'plan-summary',
        title: 'Plan ąćęłńóśźż',
        restSeconds: 90,
        exercises: [
          {
            name: 'Deska',
            targetSets: 3,
            targetReps: 0,
            progressionStep: 2.5,
            targetDurationSec: 60,
            sets: [
              { bodyweight: false, durationSec: 60 },
              { bodyweight: false, durationSec: 60 },
              { bodyweight: false, durationSec: 60 },
            ],
            setsSummary: '3×60 s',
          },
          {
            name: 'Kardio łagodne',
            targetSets: 1,
            targetReps: 0,
            progressionStep: 2.5,
            targetDurationSec: 2700,
            sets: [{ bodyweight: false, durationSec: 2700 }],
            setsSummary: '45 min',
          },
          {
            name: 'Interwały żwawe',
            targetSets: 3,
            targetReps: 0,
            progressionStep: 2.5,
            targetDistanceKm: 0.4,
            sets: [
              { bodyweight: false, distanceKm: 0.4 },
              { bodyweight: false, distanceKm: 0.4 },
              { bodyweight: false, distanceKm: 0.4 },
            ],
            setsSummary: '3×400 m',
          },
          {
            name: 'Bieg ąćęłńóśźż',
            targetSets: 1,
            targetReps: 0,
            progressionStep: 2.5,
            targetDistanceKm: 5,
            targetDurationSec: 1650,
            sets: [{ bodyweight: false, distanceKm: 5, durationSec: 1650 }],
            setsSummary: '5 km 27:30',
          },
          {
            name: 'Podciąganie',
            targetSets: 3,
            targetReps: 10,
            progressionStep: 2.5,
            sets: [
              { bodyweight: true, reps: 10 },
              { bodyweight: true, reps: 8 },
              { bodyweight: true, reps: 6 },
            ],
            setsSummary: 'MC × 10, 8, 6',
          },
          {
            name: 'Przysiad',
            targetSets: 3,
            targetReps: 5,
            suggestedWeight: 102.5,
            progressionStep: 2.5,
            setsSummary: '102,5 kg 3×5',
          },
        ],
      },
      {
        pageId: 'plan-structured-only',
        title: 'Plan bez podsumowania',
        restSeconds: 120,
        exercises: [
          {
            name: 'Deska',
            targetSets: 3,
            targetReps: 0,
            progressionStep: 0,
            targetDurationSec: 60,
          },
          {
            name: 'Kardio',
            targetSets: 1,
            targetReps: 0,
            progressionStep: 0,
            targetDurationSec: 2700,
          },
          {
            name: 'Interwały',
            targetSets: 3,
            targetReps: 0,
            progressionStep: 0,
            targetDistanceKm: 0.4,
          },
          {
            name: 'Bieg',
            targetSets: 1,
            targetReps: 0,
            progressionStep: 0,
            targetDistanceKm: 5,
            targetDurationSec: 1650,
          },
        ],
      },
    ],
    progress: [],
    volume: [],
    weighIns: [],
    catalog: [],
  };
}

describe('GymView plan cards', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    window.localStorage.clear();
    useAppStore.setState({
      client: null,
      gymSummary: buildSummary(),
      gymUnit: 'kg',
      extensions: [],
      loadGymSummary: vi.fn(async () => {}) as never,
      startGymPlan: vi.fn(async () => null) as never,
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  it('shows accurate setsSummary for timed, distance, bodyweight, and weighted exercises', () => {
    render(<GymView />);
    const planCard = screen.getByTestId('gym-plan-plan-summary');
    fireEvent.click(planCard.querySelector('button[aria-expanded]')!);

    expect(planCard.textContent).toContain('Deska · 3×60 s');
    expect(planCard.textContent).toContain('Kardio łagodne · 45 min');
    expect(planCard.textContent).toContain('Interwały żwawe · 3×400 m');
    expect(planCard.textContent).toContain('Bieg ąćęłńóśźż · 5 km 27:30');
    expect(planCard.textContent).toContain('Podciąganie · MC × 10, 8, 6');
    expect(planCard.textContent).toContain('Przysiad · 102,5 kg 3×5');
    expect(planCard.textContent).not.toContain('3 × 8');
    expect(planCard.textContent).not.toContain('3 × 0');
  });

  it('falls back to targetDurationSec and targetDistanceKm when setsSummary is absent', () => {
    render(<GymView />);
    const planCard = screen.getByTestId('gym-plan-plan-structured-only');
    fireEvent.click(planCard.querySelector('button[aria-expanded]')!);

    expect(planCard.textContent).toContain('Deska · 3×60 s');
    expect(planCard.textContent).toContain('Kardio · 45 min');
    expect(planCard.textContent).toContain('Interwały · 3×400 m');
    expect(planCard.textContent).toContain('Bieg · 5 km 27:30');
    expect(planCard.textContent).not.toContain('3 × 8');
    expect(planCard.textContent).not.toContain('1 × 8');
    expect(planCard.textContent).not.toContain('3 × 0');
  });

  it('keeps mixed sets via structured sets array when setsSummary is absent', () => {
    const summary = buildSummary();
    summary.plans.push({
      pageId: 'plan-mixed-sets',
      title: 'Plan mieszany',
      restSeconds: 120,
      exercises: [
        {
          name: 'Martwy ciąg',
          targetSets: 4,
          targetReps: 5,
          suggestedWeight: 100,
          progressionStep: 2.5,
          targetDurationSec: 30,
          sets: [
            { bodyweight: false, weight: 100, reps: 5 },
            { bodyweight: false, weight: 100, reps: 5 },
            { bodyweight: false, weight: 100, reps: 5 },
            { bodyweight: false, durationSec: 30 },
          ],
        },
        {
          name: 'Podciąganie',
          targetSets: 3,
          targetReps: 10,
          progressionStep: 0,
          sets: [
            { bodyweight: true, reps: 10 },
            { bodyweight: true, reps: 8 },
            { bodyweight: true, reps: 6 },
          ],
        },
      ],
    });
    useAppStore.setState({ gymSummary: summary });
    render(<GymView />);
    const planCard = screen.getByTestId('gym-plan-plan-mixed-sets');
    fireEvent.click(planCard.querySelector('button[aria-expanded]')!);

    expect(planCard.textContent).toContain('Martwy ciąg · 100 kg 3×5; 30 s');
    expect(planCard.textContent).toContain('Podciąganie · BW × 10, 8, 6');
  });
});
