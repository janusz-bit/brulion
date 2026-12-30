import type {
  GymWeighInDto,
  GymWorkoutDto,
  HabitEntry,
  RpcParams,
} from '../../../protocol';
import { HABITS_TODAY, computeHabitStreak } from '../seedFeatures';
import type { MockContext, MockHandlerMap } from '../types';

type StudyGymMethod =
  | 'flashcards.due'
  | 'flashcards.saveOcclusion'
  | 'flashcards.review'
  | 'flashcards.undo'
  | 'flashcards.stats'
  | 'flashcards.getSettings'
  | 'flashcards.saveSettings'
  | 'flashcards.fitFsrs'
  | 'habits.summary'
  | 'habits.toggle'
  | 'habits.create'
  | 'habits.update'
  | 'habits.delete'
  | 'habits.log'
  | 'gym.summary'
  | 'gym.logSet'
  | 'gym.startPlan'
  | 'gym.toggleExercise'
  | 'gym.logWeight'
  | 'gym.exercises';

export function createStudyGymHandlers(ctx: MockContext): Pick<MockHandlerMap, StudyGymMethod> {
  let nextUndoId = 1;
  const flashcardUndoSnapshots = new Map<
    string,
    { card: MockContext['dueFlashcards'][number]; index: number; reviewedToday: number }
  >();

  return {
    'flashcards.due': () => {
    return {
      dueCount: ctx.dueFlashcards.length,
      reviewedToday: ctx.flashcardsReviewedToday,
      cards: ctx.dueFlashcards.map((card) => ({ ...card })),
      decks: [],
      occlusionImages: ctx.occlusionImages.map((img) => ({
        ...img,
        masks: img.masks.map((m) => ({ ...m })),
      })),
    };
    },

    'flashcards.saveOcclusion': (params) => {
    const p = params as RpcParams<'flashcards.saveOcclusion'>;
    const masks = p.masks.map((m) => ({ ...m, label: m.label ?? '', hint: m.hint ?? '' }));
    const at = ctx.occlusionImages.findIndex(
      (img) => img.pageId === p.pageId && img.imageLine === p.imageLine && img.image === p.image,
    );
    if (at < 0) {
      throw new Error(`The picture is no longer on that line of the note: ${p.image}`);
    }
    ctx.occlusionImages[at] = { ...ctx.occlusionImages[at]!, masks };
    return {
      pageId: p.pageId,
      imageLine: p.imageLine,
      masks: masks.length,
      changed: true,
    };
    },

    'flashcards.review': (params) => {
    const p = params as RpcParams<'flashcards.review'>;
    const cardIndex = ctx.dueFlashcards.findIndex((c) => c.id === p.cardId);
    if (cardIndex < 0) {
      throw new Error(`Flashcard not found: ${p.cardId}`);
    }
    const card = ctx.dueFlashcards[cardIndex]!;
    const undoId = `mock-fc-undo-${nextUndoId++}`;
    flashcardUndoSnapshots.set(undoId, {
      card: { ...card },
      index: cardIndex,
      reviewedToday: ctx.flashcardsReviewedToday,
    });
    const baseDays = Math.max(1, card.intervalDays);
    const nextIntervalDays =
      p.rating === 1
        ? 1
        : p.rating === 2
          ? Math.max(2, Math.round(baseDays * 1.3))
          : p.rating === 3
            ? Math.max(3, Math.round(baseDays * 2.5))
            : Math.max(6, Math.round(baseDays * 4));
    ctx.dueFlashcards = ctx.dueFlashcards.filter((c) => c.id !== p.cardId);
    ctx.flashcardsReviewedToday += 1;
    return {
      cardId: p.cardId,
      nextIntervalDays,
      remaining: ctx.dueFlashcards.length,
      undoSteps: [{ mockUndoId: undoId }],
    };
    },

    'flashcards.undo': (params) => {
    const p = params as RpcParams<'flashcards.undo'>;
    let stepsUndone = 0;
    for (const step of [...p.steps].reverse()) {
      const mockUndoId =
        step && typeof step === 'object' && 'mockUndoId' in step
          ? String((step as { mockUndoId?: unknown }).mockUndoId ?? '')
          : '';
      if (!mockUndoId) continue;
      const snap = flashcardUndoSnapshots.get(mockUndoId);
      if (!snap) {
        throw new Error('Cannot undo: review snapshot is no longer available');
      }
      flashcardUndoSnapshots.delete(mockUndoId);
      if (!ctx.dueFlashcards.some((c) => c.id === snap.card.id)) {
        const at = Math.min(Math.max(0, snap.index), ctx.dueFlashcards.length);
        ctx.dueFlashcards = [
          ...ctx.dueFlashcards.slice(0, at),
          { ...snap.card },
          ...ctx.dueFlashcards.slice(at),
        ];
      }
      ctx.flashcardsReviewedToday = Math.max(0, snap.reviewedToday);
      stepsUndone += 1;
    }
    return {
      undone: stepsUndone > 0,
      stepsUndone,
    };
    },

    'flashcards.stats': () => {
    return {
      totalCards: ctx.dueFlashcards.length + ctx.flashcardsReviewedToday,
      dueCount: ctx.dueFlashcards.length,
      newCount: Math.max(0, ctx.dueFlashcards.length - 1),
      learningCount: 1,
      reviewCount: ctx.flashcardsReviewedToday,
      reviewedToday: ctx.flashcardsReviewedToday,
      retention30dPct: 88.5,
      totalReviews30d: 42 + ctx.flashcardsReviewedToday,
      streakDays: 5,
      dailyReviews: [
        { date: '2026-12-05', again: 1, hard: 2, good: 6, easy: 2 },
        { date: '2026-12-06', again: 0, hard: 1, good: 8, easy: 3 },
        { date: '2026-12-07', again: 0, hard: 1, good: ctx.flashcardsReviewedToday, easy: 1 },
      ],
      forecast7d: [
        { date: '2026-12-07', count: ctx.dueFlashcards.length },
        { date: '2026-12-08', count: 3 },
        { date: '2026-12-09', count: 5 },
        { date: '2026-12-10', count: 2 },
        { date: '2026-12-11', count: 4 },
        { date: '2026-12-12', count: 1 },
        { date: '2026-12-13', count: 2 },
      ],
      usingCustomWeights: ctx.flashcardsSettings.usingCustomWeights,
      loggedReviews: 42 + ctx.flashcardsReviewedToday,
      minReviewsForFit: 64,
    };
    },

    'flashcards.getSettings': () => {
    return { ...ctx.flashcardsSettings, tags: [...ctx.flashcardsSettings.tags], fsrsWeights: [...ctx.flashcardsSettings.fsrsWeights] };
    },

    'flashcards.saveSettings': (params) => {
    const p = params as RpcParams<'flashcards.saveSettings'>;
    ctx.flashcardsSettings = {
      ...ctx.flashcardsSettings,
      ...(p.newPerDay !== undefined ? { newPerDay: Math.min(999, Math.max(0, Math.round(p.newPerDay))) } : {}),
      ...(p.desiredRetention !== undefined ? { desiredRetention: Math.min(97, Math.max(70, Math.round(p.desiredRetention))) } : {}),
      ...(p.tags !== undefined ? { tags: [...p.tags] } : {}),
      ...(p.singleLineSeparator !== undefined ? { singleLineSeparator: p.singleLineSeparator } : {}),
      ...(p.singleLineReversedSeparator !== undefined
        ? { singleLineReversedSeparator: p.singleLineReversedSeparator }
        : {}),
      ...(p.multilineSeparator !== undefined ? { multilineSeparator: p.multilineSeparator } : {}),
      ...(p.multilineReversedSeparator !== undefined
        ? { multilineReversedSeparator: p.multilineReversedSeparator }
        : {}),
      ...(p.multilineEndMarker !== undefined ? { multilineEndMarker: p.multilineEndMarker } : {}),
      ...(p.clozeHighlights !== undefined ? { clozeHighlights: p.clozeHighlights } : {}),
      ...(p.clozeBold !== undefined ? { clozeBold: p.clozeBold } : {}),
      ...(p.clozeCurly !== undefined ? { clozeCurly: p.clozeCurly } : {}),
      ...(p.foldersAsDecks !== undefined ? { foldersAsDecks: p.foldersAsDecks } : {}),
      ...(p.typeAnswer !== undefined ? { typeAnswer: p.typeAnswer } : {}),
      ...(p.openRandomNote !== undefined ? { openRandomNote: p.openRandomNote } : {}),
      ...(p.reviewTags !== undefined ? { reviewTags: [...p.reviewTags] } : {}),
      ...(p.tagsToIgnore !== undefined ? { tagsToIgnore: [...p.tagsToIgnore] } : {}),
      ...(p.noteTagsToIgnore !== undefined ? { noteTagsToIgnore: [...p.noteTagsToIgnore] } : {}),
      ...(p.foldersToIgnore !== undefined ? { foldersToIgnore: [...p.foldersToIgnore] } : {}),
      ...(p.clozePatterns !== undefined ? { clozePatterns: [...p.clozePatterns] } : {}),
      ...(p.baseEase !== undefined ? { baseEase: Math.min(1000, Math.max(130, Math.round(p.baseEase))) } : {}),
      ...(p.easyBonus !== undefined ? { easyBonus: Math.min(5, Math.max(1, p.easyBonus)) } : {}),
      ...(p.lapsesIntervalChange !== undefined ? { lapsesIntervalChange: Math.min(1, Math.max(0.1, p.lapsesIntervalChange)) } : {}),
      ...(p.maxNoteInterval !== undefined ? { maxNoteInterval: Math.min(36525, Math.max(1, Math.round(p.maxNoteInterval))) } : {}),
      ...(p.loadBalance !== undefined ? { loadBalance: p.loadBalance } : {}),
    };
    return { ...ctx.flashcardsSettings, tags: [...ctx.flashcardsSettings.tags], fsrsWeights: [...ctx.flashcardsSettings.fsrsWeights] };
    },

    'flashcards.fitFsrs': (params) => {
    const p = params as RpcParams<'flashcards.fitFsrs'>;
    if (p.resetToDefaults) {
      ctx.flashcardsSettings = { ...ctx.flashcardsSettings, usingCustomWeights: false };
      return {
        fitted: false,
        saved: true,
        reset: true,
        cards: 0,
        reviews: 0,
        needed: 64,
        lossBefore: 0,
        lossAfter: 0,
        improvementPct: 0,
        weights: [...ctx.flashcardsSettings.fsrsWeights],
        summary: 'Restored default FSRS-6 parameters.',
      };
    }
    return {
      fitted: false,
      saved: false,
      reset: false,
      cards: 4,
      reviews: 42 + ctx.flashcardsReviewedToday,
      needed: 64,
      lossBefore: 0.41,
      lossAfter: 0.41,
      improvementPct: 0,
      weights: [...ctx.flashcardsSettings.fsrsWeights],
      summary: `Not enough reviews yet: ${42 + ctx.flashcardsReviewedToday} of 64 needed.`,
    };
    },

    'habits.summary': () => {
    return {
      today: HABITS_TODAY,
      habits: ctx.habits.map((h) => ({ ...h, last14Days: [...h.last14Days] })),
    };
    },

    'habits.toggle': (params) => {
    const p = params as RpcParams<'habits.toggle'>;
    let updated: HabitEntry | null = null;
    ctx.habits = ctx.habits.map((entry) => {
      if (entry.id !== p.habitId) return entry;
      const nextDays = [...entry.last14Days];
      let targetIdx = nextDays.length - 1;
      if (p.date) {
        const todayMs = Date.parse(`${HABITS_TODAY}T00:00:00Z`);
        const targetMs = Date.parse(`${p.date}T00:00:00Z`);
        if (!Number.isNaN(todayMs) && !Number.isNaN(targetMs)) {
          const diffDays = Math.round((todayMs - targetMs) / 86_400_000);
          const candidate = nextDays.length - 1 - diffDays;
          if (candidate >= 0 && candidate < nextDays.length) {
            targetIdx = candidate;
          }
        }
      }
      nextDays[targetIdx] = !nextDays[targetIdx];
      const completedToday = Boolean(nextDays[nextDays.length - 1]);
      const streak = computeHabitStreak(nextDays);
      updated = {
        ...entry,
        completedToday,
        streak,
        last14Days: nextDays,
      };
      return updated;
    });
    if (!updated) {
      throw new Error(`Habit not found: ${p.habitId}`);
    }
    return { habit: { ...(updated as HabitEntry), last14Days: [...(updated as HabitEntry).last14Days] } };
    },

    'habits.create': (params) => {
    const p = params as RpcParams<'habits.create'>;
    const entry: HabitEntry = {
      id: ctx.nextId('hab'),
      name: p.name.trim(),
      targetPerWeek:
        p.scheduleKind === 'weekdays'
          ? Math.max(1, p.weekdays?.length ?? 3)
          : p.scheduleKind === 'timesPerWeek'
            ? Math.max(1, Math.min(7, p.targetPerWeek ?? 3))
            : 7,
      streak: 0,
      completedToday: false,
      last14Days: Array(14).fill(false) as boolean[],
      scheduleKind: p.scheduleKind ?? 'daily',
      weekdays: p.weekdays ?? [],
      kind: p.kind ?? 'boolean',
      ...(p.kind === 'numeric'
        ? { targetValue: p.targetValue ?? 1, unit: p.unit ?? '', todayValue: 0 }
        : {}),
      bestStreak: 0,
      completionRate: null,
      completionRate30d: 0,
      streakUnit:
        p.scheduleKind === 'timesPerWeek'
          ? 'weeks'
          : p.scheduleKind === 'weekdays'
            ? 'times'
            : 'days',
      completedDates: [],
      skippedDates: [],
      valuesByDate: {},
    };
    ctx.habits = [...ctx.habits, entry];
    return { habit: { ...entry, last14Days: [...entry.last14Days] } };
    },

    'habits.update': (params) => {
    const p = params as RpcParams<'habits.update'>;
    let updated: HabitEntry | null = null;
    ctx.habits = ctx.habits.map((h) => {
      if (h.id !== p.habitId) return h;
      const next: HabitEntry = {
        ...h,
        ...(p.name !== undefined ? { name: p.name.trim() } : {}),
        ...(p.scheduleKind !== undefined ? { scheduleKind: p.scheduleKind } : {}),
        ...(p.targetPerWeek !== undefined ? { targetPerWeek: p.targetPerWeek } : {}),
        ...(p.weekdays !== undefined ? { weekdays: [...p.weekdays] } : {}),
        ...(p.kind !== undefined ? { kind: p.kind } : {}),
        ...(p.targetValue !== undefined ? { targetValue: p.targetValue } : {}),
        ...(p.unit !== undefined ? { unit: p.unit } : {}),
      };
      updated = next;
      return next;
    });
    if (!updated) throw new Error(`Habit not found: ${p.habitId}`);
    return { habit: updated };
    },

    'habits.delete': (params) => {
    const p = params as RpcParams<'habits.delete'>;
    const before = ctx.habits.length;
    ctx.habits = ctx.habits.filter((h) => h.id !== p.habitId);
    return { deleted: ctx.habits.length < before, habitId: p.habitId };
    },

    'habits.log': (params) => {
    const p = params as RpcParams<'habits.log'>;
    const targetIso = p.date?.trim() || HABITS_TODAY;
    let updated: HabitEntry | null = null;
    ctx.habits = ctx.habits.map((h) => {
      if (h.id !== p.habitId) return h;
      const completed = new Set(h.completedDates ?? []);
      const skipped = new Set(h.skippedDates ?? []);
      const values = { ...h.valuesByDate };
      if (typeof p.value === 'number' && Number.isFinite(p.value)) {
        if (p.value <= 0) {
          delete values[targetIso];
          completed.delete(targetIso);
        } else {
          values[targetIso] = p.value;
          skipped.delete(targetIso);
          if (p.value >= (h.targetValue ?? 1)) completed.add(targetIso);
          else completed.delete(targetIso);
        }
      } else if (p.state === 'done') {
        skipped.delete(targetIso);
        completed.add(targetIso);
      } else if (p.state === 'skipped') {
        completed.delete(targetIso);
        delete values[targetIso];
        skipped.add(targetIso);
      } else if (p.state === 'clear') {
        completed.delete(targetIso);
        skipped.delete(targetIso);
        delete values[targetIso];
      } else {
        skipped.delete(targetIso);
        if (completed.has(targetIso)) completed.delete(targetIso);
        else completed.add(targetIso);
      }
      const nextDays = [...h.last14Days];
      const todayMs = Date.parse(`${HABITS_TODAY}T00:00:00Z`);
      const targetMs = Date.parse(`${targetIso}T00:00:00Z`);
      const diffDays = Math.round((todayMs - targetMs) / 86_400_000);
      const idx = nextDays.length - 1 - diffDays;
      if (idx >= 0 && idx < nextDays.length) {
        nextDays[idx] = completed.has(targetIso);
      }
      const next: HabitEntry = {
        ...h,
        last14Days: nextDays,
        completedToday: Boolean(nextDays[nextDays.length - 1]),
        streak: computeHabitStreak(nextDays),
        todayValue: values[HABITS_TODAY],
        completedDates: Array.from(completed).sort(),
        skippedDates: Array.from(skipped).sort(),
        valuesByDate: values,
      };
      updated = next;
      return next;
    });
    if (!updated) throw new Error(`Habit not found: ${p.habitId}`);
    return { habit: updated };
    },

    'gym.summary': (params) => {
    const p = params as RpcParams<'gym.summary'>;
    return ctx.buildMockGymSummary(p.unit ?? ctx.mockGymUnit());
    },

    'gym.logSet': (params) => {
    const p = params as RpcParams<'gym.logSet'>;
    const todayIso = p.date ?? '2026-12-07';
    const unit = p.unit ?? ctx.mockGymUnit();
    const setsN = p.setsCount ?? 1;
    const newSets = Array.from({ length: setsN }, () => ({
      weight: p.weight,
      reps: p.reps ?? 8,
      rpe: p.rpe,
      bodyweight: p.bodyweight ?? false,
    }));
    let workout = ctx.mockGymWorkouts.find((w) => w.date === todayIso);
    if (!workout) {
      workout = {
        date: todayIso,
        pageId: `journal-${todayIso}`,
        title: p.workoutTitle ?? 'Trening',
        restSeconds: ctx.mockGymRest(),
        exercises: [],
        totalSets: 0,
        totalVolume: 0,
      };
      ctx.mockGymWorkouts = [...ctx.mockGymWorkouts, workout];
    }
    const existingEx = workout.exercises.find(
      (e) => e.name.toLowerCase() === p.exercise.trim().toLowerCase(),
    );
    const addedVol = (p.weight ?? 0) * (p.reps ?? 8) * setsN;
    if (existingEx && !existingEx.done && (p.done ?? true)) {
      // The first set done of a planned exercise: nobody did the sets it planned.
      workout.totalSets -= existingEx.sets.length;
      workout.totalVolume -= existingEx.volume;
      Object.assign(existingEx, { done: true, sets: [], volume: 0 });
    }
    if (existingEx) {
      existingEx.sets = [...existingEx.sets, ...newSets];
      existingEx.volume += addedVol;
      existingEx.lastWeight = p.weight ?? existingEx.lastWeight;
      existingEx.lastReps = p.reps ?? existingEx.lastReps;
      existingEx.rawSummary = `${existingEx.lastWeight ?? 0} ${unit} ${existingEx.sets.length}×${existingEx.lastReps ?? 8}`;
    } else {
      workout.exercises = [
        ...workout.exercises,
        {
          id: `journal-${todayIso}#L${workout.exercises.length + 2}`,
          name: p.exercise.trim(),
          pageId: `journal-${todayIso}`,
          line: workout.exercises.length + 2,
          done: p.done ?? true,
          rawSummary: `${p.weight ?? 0} ${unit} ${setsN}×${p.reps ?? 8}`,
          sets: newSets,
          volume: addedVol,
          est1rm: p.weight ? Math.round(p.weight * (1 + (p.reps ?? 8) / 30) * 10) / 10 : undefined,
          lastWeight: p.weight,
          lastReps: p.reps ?? 8,
          muscles: ['Quads'],
        },
      ];
    }
    workout.totalSets += setsN;
    workout.totalVolume += addedVol;
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'journal' });
    return {
      ok: true,
      pageId: workout.pageId,
      summary: ctx.buildMockGymSummary(unit),
      restSeconds: workout.restSeconds,
    };
    },

    'gym.startPlan': (params) => {
    const p = params as RpcParams<'gym.startPlan'>;
    const plan = ctx.mockGymPlans.find((pl) => pl.pageId === p.planPageId) ?? ctx.mockGymPlans[0]!;
    const todayIso = p.date ?? '2026-12-07';
    const workout: GymWorkoutDto = {
      date: todayIso,
      pageId: `journal-${todayIso}`,
      title: plan.title,
      planName: plan.title,
      restSeconds: plan.restSeconds,
      exercises: plan.exercises.map((ex, idx) => ({
        id: `journal-${todayIso}#L${idx + 3}`,
        name: ex.name,
        pageId: `journal-${todayIso}`,
        line: idx + 3,
        done: false,
        rawSummary: `${ex.suggestedWeight ?? 60} ${ctx.mockGymUnit()} ${ex.targetSets}×${ex.targetReps}`,
        sets: Array.from({ length: ex.targetSets }, () => ({
          weight: ex.suggestedWeight ?? 60,
          reps: ex.targetReps,
          bodyweight: false,
        })),
        volume: (ex.suggestedWeight ?? 60) * ex.targetSets * ex.targetReps,
        est1rm: ex.suggestedWeight
          ? Math.round(ex.suggestedWeight * (1 + ex.targetReps / 30) * 10) / 10
          : undefined,
        lastWeight: ex.suggestedWeight ?? 60,
        lastReps: ex.targetReps,
        muscles: ['Quads'],
      })),
      totalSets: plan.exercises.reduce((s, e) => s + e.targetSets, 0),
      totalVolume: 0,
    };
    ctx.mockGymWorkouts = [...ctx.mockGymWorkouts, workout];
    ctx.emit({ type: 'vault.changed', vaultPath: ctx.vaultPath, reason: 'journal' });
    return {
      ok: true,
      pageId: workout.pageId,
      summary: ctx.buildMockGymSummary(p.unit ?? ctx.mockGymUnit()),
    };
    },

    'gym.toggleExercise': (params) => {
    const p = params as RpcParams<'gym.toggleExercise'>;
    ctx.mockGymWorkouts = ctx.mockGymWorkouts.map((w) => ({
      ...w,
      exercises: w.exercises.map((e) =>
        e.pageId === p.pageId && e.line === p.line
          ? { ...e, done: p.done ?? !e.done }
          : e,
      ),
    }));
    return {
      ok: true,
      pageId: p.pageId,
      summary: ctx.buildMockGymSummary(),
    };
    },

    'gym.logWeight': (params) => {
    const p = params as RpcParams<'gym.logWeight'>;
    const todayIso = p.date ?? '2026-12-07';
    const prev = ctx.mockGymWeighIns[ctx.mockGymWeighIns.length - 1];
    const trend = prev
      ? Math.round((prev.trend + 0.1 * (p.weight - prev.trend)) * 10) / 10
      : p.weight;
    const entry: GymWeighInDto = {
      date: todayIso,
      weight: p.weight,
      trend,
      ...(p.bodyFatPct !== undefined ? { bodyFatPct: p.bodyFatPct } : {}),
      note: p.note ?? '',
      pageId: `journal-${todayIso}`,
    };
    ctx.mockGymWeighIns = [...ctx.mockGymWeighIns.filter((w) => w.date !== todayIso), entry];
    return {
      ok: true,
      pageId: entry.pageId,
      summary: ctx.buildMockGymSummary(p.unit ?? ctx.mockGymUnit()),
    };
    },

    'gym.exercises': (params) => {
    // A stand-in for the shell's search of the bundled catalog: the mock's few exercises,
    // matched ignoring case and diacritics.
    const p = (params ?? {}) as RpcParams<'gym.exercises'>;
    const fold = (text: string) =>
      text
        .normalize('NFD')
        .replace(/\p{M}/gu, '')
        .replace(/ł/g, 'l')
        .replace(/Ł/g, 'L')
        .toLowerCase();
    const words = fold(p.query ?? '')
      .split(/\s+/)
      .filter(Boolean);
    const muscles = p.muscles ?? [];
    const equipment = p.equipment ?? [];
    const matches = ctx.mockGymCatalog.filter(
      (item) =>
        words.every((w) =>
          fold(
            [
              item.id,
              item.name,
              ...item.primaryMuscles,
              ...item.secondaryMuscles,
              item.equipment,
            ].join(' '),
          ).includes(w),
        ) &&
        (muscles.length === 0 || item.primaryMuscles.some((m) => muscles.includes(m))) &&
        (equipment.length === 0 || equipment.includes(item.equipment)),
    );
    const facet = (values: string[]) =>
      Array.from(new Set(values))
        .sort()
        .map((id) => ({
          id,
          label: id,
          count: values.filter((v) => v === id).length,
        }));
    return {
      total: matches.length,
      locale: p.locale ?? 'pl',
      muscles: facet(ctx.mockGymCatalog.flatMap((item) => item.primaryMuscles)),
      equipment: facet(ctx.mockGymCatalog.map((item) => item.equipment)),
      items: matches.slice(0, Math.max(1, p.limit ?? 40)).map((item) => ({
        id: item.id,
        name: item.name,
        namePl: item.name,
        nameEn: item.name,
        aliases: [],
        primaryMuscles: item.primaryMuscles,
        primaryMuscleLabels: item.primaryMuscles,
        secondaryMuscles: item.secondaryMuscles,
        secondaryMuscleLabels: item.secondaryMuscles,
        equipment: item.equipment,
        equipmentLabel: item.equipment,
        category: item.category,
        categoryLabel: item.category,
        level: item.level,
        levelLabel: item.level,
        instructions: item.instructions,
        ...(item.pictures?.length ? { pictures: item.pictures } : {}),
      })),
    };
    },
  };
}
