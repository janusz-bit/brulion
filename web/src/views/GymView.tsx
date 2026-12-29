import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Film,
  Image as ImageIcon,
  Minus,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Timer,
  Trophy,
} from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  type GymCatalogExerciseDto,
  type GymExerciseEntryDto,
  type GymExerciseFacetDto,
  type GymExerciseItemDto,
  type GymPlanExerciseDto,
  type GymSetDto,
  type GymUnit,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ExerciseMedia, ExerciseThumb, findExerciseNoteMedia } from './GymExerciseMedia';
import '@/styles/views/GymView.css';

type GymTab = 'today' | 'progress' | 'volume' | 'weight' | 'catalog';

/** A catalog row: the full catalog's (`gym.exercises`) carries the names an exercise note may have. */
type CatalogRow = GymCatalogExerciseDto & { matchNames?: string[] };

/** One page of the full bundled catalog (`gym.exercises`), searched and filtered by the shell. */
interface FullCatalog {
  rows: CatalogRow[];
  total: number;
  muscles: GymExerciseFacetDto[];
  equipment: GymExerciseFacetDto[];
}

/** A full-catalog exercise as a catalog row: its labels in the view's language for display. */
function catalogRowOf(item: GymExerciseItemDto): CatalogRow {
  return {
    id: item.id,
    name: item.name,
    primaryMuscles: item.primaryMuscleLabels,
    secondaryMuscles: item.secondaryMuscleLabels,
    equipment: item.equipmentLabel,
    category: item.categoryLabel,
    level: item.levelLabel,
    instructions: item.instructions,
    pictures: item.pictures ?? [],
    matchNames: [item.name, item.namePl, item.nameEn, ...item.aliases].filter(Boolean),
  };
}
type WeightRange = '30' | '90' | '365' | 'all';

const REST_PRESETS = [60, 90, 120, 180] as const;

function slugify(s: string): string {
  return s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

function fmtNum(n: number): string {
  return Number.isInteger(n) ? String(n) : Number(n.toFixed(1)).toString();
}

function fmtTimer(seconds: number): string {
  const clamped = Math.max(0, Math.ceil(seconds));
  const m = Math.floor(clamped / 60);
  const s = clamped % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

function localTodayIso(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function fmtDurationSec(sec: number): string {
  if (sec >= 120 && sec % 60 === 0) return `${sec / 60} min`;
  return `${Math.round(sec)} s`;
}

function fmtClockSec(sec: number): string {
  const whole = Math.max(0, Math.round(sec));
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = whole % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
    : `${m}:${String(s).padStart(2, '0')}`;
}

function fmtDistanceKm(km: number): string {
  return km < 1 ? `${Number((km * 1000).toFixed(2))} m` : `${Number(km.toFixed(2))} km`;
}

function samePlanSetGroup(a: GymSetDto, b: GymSetDto): boolean {
  const sameLoad =
    a.bodyweight === b.bodyweight &&
    (a.weight ?? null) === (b.weight ?? null) &&
    (a.rpe ?? null) === (b.rpe ?? null);
  if (!sameLoad) return false;
  if (a.distanceKm != null || b.distanceKm != null) {
    return a.distanceKm === b.distanceKm && (a.durationSec ?? null) === (b.durationSec ?? null);
  }
  if (a.reps != null || b.reps != null) {
    return (
      a.reps != null && b.reps != null && a.durationSec == null && b.durationSec == null
    );
  }
  return a.durationSec === b.durationSec;
}

function formatPlanSetGroup(group: GymSetDto[], unit: GymUnit): string {
  const first = group[0]!;
  const load = first.bodyweight
    ? first.weight != null && Math.abs(first.weight) > 0.01
      ? `BW${first.weight > 0 ? '+' : ''}${fmtNum(first.weight)} ${unit}`
      : 'BW'
    : first.weight != null && first.weight > 0
      ? `${fmtNum(first.weight)} ${unit}`
      : '';
  const parts: string[] = [];
  if (first.distanceKm != null && first.distanceKm > 0) {
    let d = fmtDistanceKm(first.distanceKm);
    if (first.durationSec != null && first.durationSec > 0) {
      d += ` ${fmtClockSec(first.durationSec)}`;
    }
    if (group.length > 1) d = `${group.length}×${d}`;
    if (load) parts.push(load);
    parts.push(d);
  } else if (first.reps != null) {
    if (load) parts.push(load);
    const allSame = group.every((s) => s.reps === first.reps);
    if (allSame && group.length > 1) {
      parts.push(`${group.length}×${first.reps}`);
    } else {
      parts.push(`× ${group.map((s) => s.reps ?? 0).join(', ')}`);
    }
  } else if (first.durationSec != null && first.durationSec > 0) {
    const d = fmtDurationSec(first.durationSec);
    if (load) parts.push(load);
    parts.push(group.length > 1 ? `${group.length}×${d}` : d);
  }
  if (first.rpe != null) parts.push(`@${fmtNum(first.rpe)}`);
  return parts.join(' ');
}

export function formatGymPlanExerciseMeta(ex: GymPlanExerciseDto, unit: GymUnit): string {
  if (ex.setsSummary?.trim()) {
    return ex.setsSummary.trim();
  }
  if (ex.sets && ex.sets.length > 0) {
    const groups: string[] = [];
    let start = 0;
    while (start < ex.sets.length) {
      let end = start + 1;
      while (end < ex.sets.length && samePlanSetGroup(ex.sets[start]!, ex.sets[end]!)) {
        end += 1;
      }
      const formatted = formatPlanSetGroup(ex.sets.slice(start, end), unit);
      if (formatted) groups.push(formatted);
      start = end;
    }
    if (groups.length > 0) return groups.join('; ');
  }
  if (ex.targetDistanceKm != null && ex.targetDistanceKm > 0) {
    let d = fmtDistanceKm(ex.targetDistanceKm);
    if (ex.targetDurationSec != null && ex.targetDurationSec > 0) {
      d += ` ${fmtClockSec(ex.targetDurationSec)}`;
    }
    return ex.targetSets > 1 ? `${ex.targetSets}×${d}` : d;
  }
  if (ex.targetDurationSec != null && ex.targetDurationSec > 0) {
    const d = fmtDurationSec(ex.targetDurationSec);
    return ex.targetSets > 1 ? `${ex.targetSets}×${d}` : d;
  }
  return `${ex.targetSets} × ${ex.targetReps}${
    ex.suggestedWeight != null ? ` · ${fmtNum(ex.suggestedWeight)} ${unit}` : ''
  }`;
}

export interface LocalSetRow {
  weight: number;
  reps: number;
  done: boolean;
}

export function formatGymSetsSpec(rows: LocalSetRow[], unit: GymUnit): string {
  if (rows.length === 0) return '';
  const runs: Array<{ weight: number; reps: number; count: number }> = [];
  for (const row of rows) {
    const prev = runs[runs.length - 1];
    if (prev && Math.abs(prev.weight - row.weight) < 1e-6 && prev.reps === row.reps) {
      prev.count += 1;
    } else {
      runs.push({ weight: row.weight, reps: row.reps, count: 1 });
    }
  }
  return runs
    .map((run) => {
      if (run.weight > 0) {
        return run.count > 1
          ? `${fmtNum(run.weight)} ${unit} ${run.count}×${run.reps}`
          : `${fmtNum(run.weight)} ${unit} × ${run.reps}`;
      }
      return `${run.count}×${run.reps}`;
    })
    .join('; ');
}

/** Does the set spec start at this token? The same test as `parse_exercise_line` in gym.rs. */
function startsGymSetSpec(token: string): boolean {
  const lower = token.toLowerCase();
  return (
    /^[0-9]/.test(token) ||
    token.startsWith('@') ||
    lower === 'mc' ||
    lower === 'bw' ||
    /^(?:mc|bw)[+-]/.test(lower)
  );
}

/**
 * Splits the text after the checkbox into the exercise's name as it is written (a `[[wiki]]` link
 * kept verbatim, alias included) and everything after it (the set spec and trailing meta).
 */
function splitGymExerciseName(
  afterCheckbox: string,
  exerciseName: string,
): { nameToken: string; rest: string } {
  if (afterCheckbox.startsWith('[[')) {
    const close = afterCheckbox.indexOf(']]', 2);
    if (close >= 0) {
      return {
        nameToken: afterCheckbox.slice(0, close + 2),
        rest: afterCheckbox.slice(close + 2),
      };
    }
  }
  const name = exerciseName.trim();
  if (name && afterCheckbox.startsWith(name)) {
    const rest = afterCheckbox.slice(name.length);
    if (rest === '' || /^\s/.test(rest)) return { nameToken: name, rest };
  }
  // The line does not spell the name as given (e.g. runs of spaces gym.rs collapses): the name
  // ends where the set spec starts, as gym.rs decides it.
  const tokenRe = /\s+(\S+)/g;
  for (let m = tokenRe.exec(afterCheckbox); m; m = tokenRe.exec(afterCheckbox)) {
    if (startsGymSetSpec(m[1] ?? '')) {
      return { nameToken: name, rest: afterCheckbox.slice(m.index) };
    }
  }
  return { nameToken: name, rest: '' };
}

export function formatGymExerciseLine(
  existingLine: string,
  exerciseName: string,
  rows: LocalSetRow[],
  unit: GymUnit,
  done: boolean,
): string {
  const indentMatch = /^(\s*)/.exec(existingLine);
  const indent = indentMatch ? indentMatch[1] : '  ';
  const trimmed = existingLine.trim();
  const bullet = trimmed.startsWith('* ') ? '* ' : '- ';
  const afterBullet = trimmed.replace(/^[-*]\s+/, '');
  const afterCheckbox = afterBullet.replace(/^\[[xX\s-]\]\s+/, '');
  const { nameToken, rest } = splitGymExerciseName(afterCheckbox, exerciseName);
  // Searched only after the name: a name may itself hold ` — `, ` (`, ` #`, ` //` or ` ^`.
  const trailingMetaMatch = /(\s+(?:✅|❌|📅|⏳|🛫|⏰|🔁|\/\/|—|\(|\^|#).*)$/.exec(rest);
  const trailingMeta = trailingMetaMatch ? trailingMetaMatch[1] : '';
  const spec = formatGymSetsSpec(rows, unit);
  const box = done ? '[x]' : '[ ]';
  return `${indent}${bullet}${box} ${nameToken}${spec ? ` ${spec}` : ''}${trailingMeta}`;
}

/** `line` with its task box ticked or not, everything else as written. */
function setGymExerciseBox(line: string, done: boolean): string {
  const start = /^(\s*[-*]\s+)(?:(\[[xX\s-]\])\s+)?/.exec(line);
  if (!start) return line;
  const [whole, bullet, box] = start;
  // As gym.rs reads it: a line without a box is done.
  if ((box === undefined || box === '[x]' || box === '[X]') === done) return line;
  return `${bullet}${done ? '[x]' : '[ ]'} ${line.slice(whole.length)}`;
}

/**
 * Set writes of one page, one after another. Each write rewrites one exercise line of the whole
 * workout note (read, edit the line, save), so two overlapping writes would both start from the
 * same content and the later one would drop the earlier one's edit. Queued per page id, each
 * write reads the page only when its turn comes. Module-level, so writes still in flight when
 * the view is left (or remounted) stay in the same queue.
 */
const pageWriteChains = new Map<string, Promise<void>>();

function enqueuePageWrite<T>(pageId: string, task: () => Promise<T>): Promise<T> {
  const previous = pageWriteChains.get(pageId) ?? Promise.resolve();
  // A failed write must not block the ones after it.
  const run = previous.then(task, task);
  const settled = run.then(
    () => undefined,
    () => undefined,
  );
  pageWriteChains.set(pageId, settled);
  void settled.then(() => {
    if (pageWriteChains.get(pageId) === settled) pageWriteChains.delete(pageId);
  });
  return run;
}

/**
 * `content` with line `index` (0-based) replaced, every line ending (`\n` or `\r\n`) and every
 * other byte kept as it is; `null` when there is no such line.
 */
export function replaceContentLine(
  content: string,
  index: number,
  edit: (line: string) => string,
): string | null {
  // Odd entries are the line endings themselves.
  const parts = content.split(/(\r?\n)/);
  const at = index * 2;
  if (index < 0 || at >= parts.length) return null;
  parts[at] = edit(parts[at] ?? '');
  return parts.join('');
}

export function GymView() {
  const { t, tp, language } = useI18n();
  const summary = useAppStore((s) => s.gymSummary);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const unit = useAppStore((s) => s.gymUnit);
  const extensions = useAppStore((s) => s.extensions);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const loadGymSummary = useAppStore((s) => s.loadGymSummary);
  const setGymUnit = useAppStore((s) => s.setGymUnit);
  const setGymRest = useAppStore((s) => s.setGymRest);
  const logGymSet = useAppStore((s) => s.logGymSet);
  const startGymPlan = useAppStore((s) => s.startGymPlan);
  const toggleGymExercise = useAppStore((s) => s.toggleGymExercise);
  const logGymWeight = useAppStore((s) => s.logGymWeight);
  const client = useAppStore((s) => s.client);
  const savePageContent = useAppStore((s) => s.savePageContent);
  const openPage = useAppStore((s) => s.openPage);
  const pushToast = useAppStore((s) => s.pushToast);
  const paletteOpen = useAppStore((s) => s.paletteOpen);
  const switcherOpen = useAppStore((s) => s.switcherOpen);
  const shortcutsOpen = useAppStore((s) => s.shortcutsOpen);
  const startGlobalTimer = useAppStore((s) => s.startGlobalTimer);
  const toggleTimerPause = useAppStore((s) => s.toggleTimerPause);
  const addTimerSeconds = useAppStore((s) => s.addTimerSeconds);
  const stopGlobalTimer = useAppStore((s) => s.stopGlobalTimer);

  const [activeTab, setActiveTab] = useState<GymTab>('today');
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Rest timer (timestamp-based so tab sleep does not drift)
  const restPreset = summary?.restSeconds ?? 120;
  const [restDuration, setRestDuration] = useState<number>(0);
  const [restRemaining, setRestRemaining] = useState<number>(0);
  const [restEndAt, setRestEndAt] = useState<number | null>(null);
  const [restState, setRestState] = useState<'idle' | 'running' | 'paused' | 'done'>('idle');
  const [autoRest, setAutoRest] = useState<boolean>(true);

  // Today tab state
  const [expandedPlanId, setExpandedPlanId] = useState<string | null>(null);
  const [expandedExerciseId, setExpandedExerciseId] = useState<string | null>(null);
  const [showAddExerciseForm, setShowAddExerciseForm] = useState(false);
  const [logExercise, setLogExercise] = useState('');
  const [logWeight, setLogWeight] = useState('60');
  const [logReps, setLogReps] = useState('8');
  const [logSets, setLogSets] = useState('3');
  const [setDrafts, setSetDrafts] = useState<Record<string, LocalSetRow[]>>({});

  // Progress tab state
  const [progressSearch, setProgressSearch] = useState('');
  const [selectedProgressName, setSelectedProgressName] = useState<string | null>(null);
  const progressSearchRef = useRef<HTMLInputElement | null>(null);

  // Volume tab state
  const [weekOffset, setWeekOffset] = useState(0); // 0 = current (latest) week

  // Weight tab state
  const [weighWeight, setWeighWeight] = useState('');
  const [weighFat, setWeighFat] = useState('');
  const [weighNote, setWeighNote] = useState('');
  const [weightRange, setWeightRange] = useState<WeightRange>('90');
  const [confirmReplaceToday, setConfirmReplaceToday] = useState(false);

  // Catalog tab state
  const [catalogSearch, setCatalogSearch] = useState('');
  const [catalogMuscles, setCatalogMuscles] = useState<string[]>([]);
  const [catalogEquipment, setCatalogEquipment] = useState<string[]>([]);
  const [expandedCatalogId, setExpandedCatalogId] = useState<string | null>(null);
  const [catalogLimit, setCatalogLimit] = useState(50);
  const [fullCatalog, setFullCatalog] = useState<FullCatalog | null>(null);
  const [mediaOpenIds, setMediaOpenIds] = useState<Set<string>>(() => new Set());
  const catalogSearchRef = useRef<HTMLInputElement | null>(null);
  const logExerciseRef = useRef<HTMLInputElement | null>(null);

  const gymExtension = useMemo(
    () =>
      extensions.find(
        (ext) =>
          ext.id === 'silownia' ||
          ext.id === 'ext-gym' ||
          ext.id === 'gym' ||
          /^(siłownia|silownia|gym)$/i.test(ext.name.trim()),
      ) ?? null,
    [extensions],
  );
  const pluginDisabled = gymExtension !== null && !gymExtension.enabled;

  const refresh = useCallback(async () => {
    setErrorMsg(null);
    try {
      await loadGymSummary(8);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }, [loadGymSummary]);

  useEffect(() => {
    void refresh();
  }, [refresh, vaultPath]);

  // The full bundled catalog (879 exercises with instructions and photos), searched and filtered
  // by the shell's `gym.exercises` on every platform: Tauri desktop and mobile, the browser build.
  // Until it answers (or if it fails), the 16 exercises of `gym.summary` stand in.
  useEffect(() => {
    if (activeTab !== 'catalog' || !client) return;
    let cancelled = false;
    const query = catalogSearch.trim();
    void client
      .call('gym.exercises', {
        ...(query ? { query } : {}),
        muscles: catalogMuscles,
        equipment: catalogEquipment,
        locale: language,
        limit: catalogLimit,
      })
      .then((res) => {
        if (cancelled) return;
        setFullCatalog({
          rows: res.items.map(catalogRowOf),
          total: res.total,
          muscles: res.muscles,
          equipment: res.equipment ?? [],
        });
      })
      .catch(() => {
        if (!cancelled) setFullCatalog(null);
      });
    return () => {
      cancelled = true;
    };
  }, [activeTab, client, catalogSearch, catalogMuscles, catalogEquipment, catalogLimit, language]);

  // Rest timer ticker
  useEffect(() => {
    if (restState !== 'running' || restEndAt == null) return;
    const tick = () => {
      const rem = (restEndAt - Date.now()) / 1000;
      if (rem <= 0) {
        setRestRemaining(0);
        setRestEndAt(null);
        setRestState('done');
        if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
          navigator.vibrate([120, 80, 120]);
        }
      } else {
        setRestRemaining(rem);
      }
    };
    tick();
    const id = window.setInterval(tick, 250);
    return () => window.clearInterval(id);
  }, [restState, restEndAt]);

  const startRestTimer = useCallback(
    (seconds?: number, subject?: string) => {
      const dur = seconds ?? restPreset;
      setRestDuration(dur);
      setRestRemaining(dur);
      setRestEndAt(Date.now() + dur * 1000);
      setRestState('running');
      startGlobalTimer({
        id: 'gym-rest',
        kind: 'rest',
        subject: subject ?? t('navGym'),
        durationSeconds: dur,
        originDestination: 'gym',
      });
    },
    [restPreset, startGlobalTimer, t],
  );

  const toggleRestPause = useCallback(() => {
    if (restState === 'running') {
      const rem = restEndAt != null ? Math.max(0, (restEndAt - Date.now()) / 1000) : restRemaining;
      setRestRemaining(rem);
      setRestEndAt(null);
      setRestState('paused');
      toggleTimerPause('gym-rest');
    } else if (restState === 'paused') {
      setRestEndAt(Date.now() + restRemaining * 1000);
      setRestState('running');
      toggleTimerPause('gym-rest');
    } else {
      startRestTimer(restPreset);
    }
  }, [restState, restEndAt, restRemaining, restPreset, startRestTimer, toggleTimerPause]);

  const addRest30 = useCallback(() => {
    if (restState === 'running' && restEndAt != null) {
      setRestDuration((d) => d + 30);
      setRestEndAt((e) => (e ?? Date.now()) + 30_000);
      setRestRemaining((r) => r + 30);
      addTimerSeconds('gym-rest', 30);
    } else if (restState === 'paused') {
      setRestDuration((d) => d + 30);
      setRestRemaining((r) => r + 30);
      addTimerSeconds('gym-rest', 30);
    } else {
      startRestTimer(restPreset + 30);
    }
  }, [restState, restEndAt, restPreset, startRestTimer, addTimerSeconds]);

  const resetRestTimer = useCallback(() => {
    setRestState('idle');
    setRestEndAt(null);
    setRestRemaining(0);
    stopGlobalTimer('gym-rest');
  }, [stopGlobalTimer]);

  const todayWorkouts = summary?.todayWorkouts ?? [];
  const hasTodayWorkout = todayWorkouts.length > 0;
  const activeUnit = summary?.unit ?? unit;
  const weightStep = activeUnit === 'lb' ? 5 : 2.5;

  // Auto-expand first incomplete exercise when workout loads
  useEffect(() => {
    if (!hasTodayWorkout) return;
    const allEx = todayWorkouts.flatMap((w) => w.exercises);
    if (expandedExerciseId && allEx.some((ex) => ex.id === expandedExerciseId)) return;
    const firstPending = allEx.find((ex) => !ex.done) ?? allEx[0];
    if (firstPending) {
      setExpandedExerciseId(firstPending.id);
    }
  }, [hasTodayWorkout, todayWorkouts, expandedExerciseId]);

  // Keep per-exercise editable set drafts in sync
  const getExerciseSets = useCallback(
    (ex: GymExerciseEntryDto): LocalSetRow[] => {
      const existing = setDrafts[ex.id];
      if (existing && existing.length === Math.max(1, ex.sets.length)) {
        return existing;
      }
      if (ex.sets.length > 0) {
        return ex.sets.map((s) => ({
          weight: s.weight ?? ex.lastWeight ?? 0,
          reps: s.reps ?? ex.lastReps ?? 8,
          done: ex.done,
        }));
      }
      return [{ weight: ex.lastWeight ?? 0, reps: ex.lastReps ?? 8, done: ex.done }];
    },
    [setDrafts],
  );

  // Debounced set writes not yet started, by exercise id.
  const persistTimersRef = useRef<
    Map<string, { timer: ReturnType<typeof setTimeout>; flush: () => void }>
  >(new Map());
  // Stepper buttons with a debounced edit waiting to be sent, by exercise id.
  const pendingStepKeysRef = useRef<Map<string, Set<string>>>(new Map());
  // Stepper buttons whose save RPC is currently in flight (ref-counted for safe release).
  const inFlightStepKeysRef = useRef<Map<string, number>>(new Map());
  const [busyStepKeys, setBusyStepKeys] = useState<ReadonlySet<string>>(() => new Set());
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);
  // Exercises whose weights or reps were changed here and are not yet written, each with the
  // number of its last change. Only these have their sets rewritten: a tick changes the box.
  const unsavedSetsRef = useRef<Map<string, number>>(new Map());
  const editCountRef = useRef(0);

  const stepActionKey = (
    exId: string,
    setIdx: number,
    field: 'weight' | 'reps',
    dir: 'inc' | 'dec',
  ) => `${exId}:${setIdx}:${field}:${dir}`;

  const claimPendingStepKeys = useCallback((exId: string): string[] => {
    const pending = pendingStepKeysRef.current.get(exId);
    if (!pending || pending.size === 0) return [];
    const claimed = [...pending];
    pendingStepKeysRef.current.delete(exId);
    const active = inFlightStepKeysRef.current;
    for (const key of claimed) {
      active.set(key, (active.get(key) ?? 0) + 1);
    }
    if (mountedRef.current) {
      setBusyStepKeys(new Set(active.keys()));
    }
    return claimed;
  }, []);

  const releaseStepKeys = useCallback((claimed: string[]) => {
    if (claimed.length === 0) return;
    const active = inFlightStepKeysRef.current;
    for (const key of claimed) {
      const nextCount = (active.get(key) ?? 0) - 1;
      if (nextCount > 0) active.set(key, nextCount);
      else active.delete(key);
    }
    if (mountedRef.current) {
      setBusyStepKeys(new Set(active.keys()));
    }
  }, []);

  /** Starts every write still waiting; resolves once the writes of all pages have landed. */
  const flushPendingSets = useCallback(async (): Promise<void> => {
    const pending = persistTimersRef.current;
    const flushes = [...pending.values()];
    pending.clear();
    for (const { timer, flush } of flushes) {
      clearTimeout(timer);
      flush();
    }
    await Promise.all(pageWriteChains.values());
  }, []);

  useEffect(
    // Leaving the view writes the last edits instead of dropping them.
    () => () => void flushPendingSets(),
    [flushPendingSets],
  );

  // The drafts are numbers of one unit in one notebook. With another unit, what still waits is
  // written in the unit it was made in; in another notebook it is dropped, not written there.
  const draftsOfRef = useRef({ unit: summary?.unit ?? unit, vaultPath });
  useLayoutEffect(() => {
    const of = draftsOfRef.current;
    const shownUnit = summary?.unit ?? unit;
    draftsOfRef.current = { unit: shownUnit, vaultPath };
    if (of.vaultPath !== vaultPath) {
      for (const { timer } of persistTimersRef.current.values()) clearTimeout(timer);
      persistTimersRef.current.clear();
      pendingStepKeysRef.current.clear();
    } else if (of.unit !== shownUnit) {
      void flushPendingSets();
    } else {
      return;
    }
    unsavedSetsRef.current.clear();
    setSetDrafts({});
  }, [summary?.unit, unit, vaultPath, flushPendingSets]);

  const persistExerciseSets = useCallback(
    async (
      ex: GymExerciseEntryDto,
      rows: LocalSetRow[],
      doneOverride?: boolean,
    ): Promise<boolean> => {
      // This write carries the newest rows: an older debounced one must not land after it.
      const pending = persistTimersRef.current.get(ex.id);
      if (pending) {
        clearTimeout(pending.timer);
        persistTimersRef.current.delete(ex.id);
      }
      if (!client) return false;
      const targetDone = doneOverride ?? ex.done;
      const edit = unsavedSetsRef.current.get(ex.id);
      const claimedStepKeys = claimPendingStepKeys(ex.id);
      return enqueuePageWrite(ex.pageId, async () => {
        try {
          // Read inside the queue: the content the writes before this one left.
          const page = await client.call('page.read', { pageId: ex.pageId });
          if (!page || typeof page.content !== 'string') return false;
          const next = replaceContentLine(page.content, ex.line, (line) =>
            edit === undefined
              ? setGymExerciseBox(line, targetDone)
              : formatGymExerciseLine(line, ex.name, rows, activeUnit, targetDone),
          );
          if (next === null) return false;
          if (next !== page.content) {
            await savePageContent(ex.pageId, next);
          }
          // A change made while this one was being written is still to be written.
          if (unsavedSetsRef.current.get(ex.id) === edit) unsavedSetsRef.current.delete(ex.id);
          if (next !== page.content) await loadGymSummary(8);
          return true;
        } catch (err) {
          setErrorMsg(err instanceof Error ? err.message : String(err));
          return false;
        } finally {
          releaseStepKeys(claimedStepKeys);
        }
      });
    },
    [client, activeUnit, savePageContent, loadGymSummary, claimPendingStepKeys, releaseStepKeys],
  );

  // The plugin's own toggle rewrites the same page: it waits its turn behind the set writes.
  const toggleExerciseQueued = useCallback(
    (params: { pageId: string; line: number; done: boolean }) =>
      enqueuePageWrite(params.pageId, () => toggleGymExercise(params)),
    [toggleGymExercise],
  );

  const schedulePersistSets = useCallback(
    (ex: GymExerciseEntryDto, nextRows: LocalSetRow[], doneFlag: boolean) => {
      const existing = persistTimersRef.current.get(ex.id);
      if (existing) clearTimeout(existing.timer);
      const flush = () => void persistExerciseSets(ex, nextRows, doneFlag);
      const timer = setTimeout(() => {
        persistTimersRef.current.delete(ex.id);
        flush();
      }, 350);
      persistTimersRef.current.set(ex.id, { timer, flush });
    },
    [persistExerciseSets],
  );

  const updateLocalSet = (
    ex: GymExerciseEntryDto,
    setIdx: number,
    patch: Partial<LocalSetRow>,
    options?: { immediate?: boolean; stepKey?: string },
  ) => {
    if (options?.stepKey) {
      if ((inFlightStepKeysRef.current.get(options.stepKey) ?? 0) > 0) return;
      let pending = pendingStepKeysRef.current.get(ex.id);
      if (!pending) {
        pending = new Set<string>();
        pendingStepKeysRef.current.set(ex.id, pending);
      }
      pending.add(options.stepKey);
    }
    const base = setDrafts[ex.id] ?? getExerciseSets(ex);
    const next = base.map((row, idx) => (idx === setIdx ? { ...row, ...patch } : row));
    if (patch.weight !== undefined || patch.reps !== undefined) {
      editCountRef.current += 1;
      unsavedSetsRef.current.set(ex.id, editCountRef.current);
    }
    setSetDrafts((prev) => ({ ...prev, [ex.id]: next }));
    const allSetsDone = next.length > 0 && next.every((r) => r.done);
    const nextDone = patch.done !== undefined ? allSetsDone : ex.done;
    if (options?.immediate) {
      void persistExerciseSets(ex, next, nextDone).then((persisted) => {
        if (!persisted && nextDone !== ex.done) {
          void toggleExerciseQueued({ pageId: ex.pageId, line: ex.line, done: nextDone }).catch(
            (err) => setErrorMsg(err instanceof Error ? err.message : String(err)),
          );
        }
      });
    } else {
      schedulePersistSets(ex, next, nextDone);
    }
  };

  const handleToggleExercise = async (ex: GymExerciseEntryDto) => {
    const nextDone = !ex.done;
    const rows = getExerciseSets(ex);
    const updatedRows = rows.map((r) => ({ ...r, done: nextDone }));
    setSetDrafts((prev) => ({ ...prev, [ex.id]: updatedRows }));
    setBusy(true);
    setErrorMsg(null);
    try {
      if (unsavedSetsRef.current.has(ex.id)) {
        const persisted = await persistExerciseSets(ex, updatedRows, nextDone);
        if (!persisted) {
          await toggleExerciseQueued({ pageId: ex.pageId, line: ex.line, done: nextDone });
        }
      } else {
        await toggleExerciseQueued({ pageId: ex.pageId, line: ex.line, done: nextDone });
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        paletteOpen ||
        switcherOpen ||
        shortcutsOpen ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      ) {
        return;
      }
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }
      if (event.key === '1') setActiveTab('today');
      else if (event.key === '2') setActiveTab('progress');
      else if (event.key === '3') setActiveTab('volume');
      else if (event.key === '4') setActiveTab('weight');
      else if (event.key === '5') setActiveTab('catalog');
      else if (event.key === 'n' || event.key === 'N') {
        event.preventDefault();
        setActiveTab('today');
        setShowAddExerciseForm(true);
        queueMicrotask(() => logExerciseRef.current?.focus());
      } else if (event.shiftKey && (event.key === 'R' || event.key === 'r')) {
        event.preventDefault();
        resetRestTimer();
      } else if (!event.shiftKey && (event.key === 'r' || event.key === 'R')) {
        event.preventDefault();
        toggleRestPause();
      } else if (event.key === '+') {
        event.preventDefault();
        addRest30();
      } else if (event.key === '/') {
        if (activeTab === 'progress') {
          event.preventDefault();
          progressSearchRef.current?.focus();
        } else if (activeTab === 'catalog') {
          event.preventDefault();
          catalogSearchRef.current?.focus();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    paletteOpen,
    switcherOpen,
    shortcutsOpen,
    activeTab,
    toggleRestPause,
    resetRestTimer,
    addRest30,
  ]);

  const handleLogExerciseSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    const name = logExercise.trim();
    if (!name || busy) return;
    const weightNum = Number.parseFloat(logWeight.replace(',', '.'));
    const repsNum = Number.parseInt(logReps, 10);
    const setsNum = Number.parseInt(logSets, 10);
    setBusy(true);
    setErrorMsg(null);
    try {
      const res = await logGymSet({
        exercise: name,
        weight: Number.isFinite(weightNum) && weightNum > 0 ? weightNum : undefined,
        reps: Number.isFinite(repsNum) && repsNum > 0 ? repsNum : 8,
        setsCount: Number.isFinite(setsNum) && setsNum > 0 ? setsNum : 3,
        done: false,
      });
      if (res?.ok) {
        setLogExercise('');
        setShowAddExerciseForm(false);
        if (autoRest) {
          startRestTimer(res.restSeconds);
        }
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStartPlan = async (planPageId: string) => {
    if (busy) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await startGymPlan({ planPageId });
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleAddSet = async (ex: GymExerciseEntryDto) => {
    const rows = getExerciseSets(ex);
    const last = rows[rows.length - 1] ?? { weight: ex.lastWeight ?? 0, reps: ex.lastReps ?? 8 };
    setBusy(true);
    setErrorMsg(null);
    try {
      if (unsavedSetsRef.current.has(ex.id)) {
        await persistExerciseSets(ex, rows, ex.done);
      }
      const res = await logGymSet({
        exercise: ex.name,
        weight: last.weight > 0 ? last.weight : undefined,
        reps: last.reps > 0 ? last.reps : 8,
        setsCount: 1,
        done: ex.done,
      });
      if (res?.ok && autoRest) {
        startRestTimer(res.restSeconds);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleUnitChange = async (next: GymUnit) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      // Weights still waiting are numbers of the unit left.
      await flushPendingSets();
      await setGymUnit(next);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleFinishWorkout = async () => {
    const allExercises = todayWorkouts.flatMap((w) => w.exercises);
    setBusy(true);
    setErrorMsg(null);
    try {
      for (const ex of allExercises) {
        const rows = getExerciseSets(ex);
        if (unsavedSetsRef.current.has(ex.id)) {
          const persisted = await persistExerciseSets(ex, rows, true);
          if (!persisted && !ex.done) {
            await toggleExerciseQueued({ pageId: ex.pageId, line: ex.line, done: true });
          }
        } else if (!ex.done) {
          await toggleExerciseQueued({ pageId: ex.pageId, line: ex.line, done: true });
        }
      }
      resetRestTimer();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  // Progress derived data
  const progressList = useMemo(() => {
    const q = progressSearch.trim().toLowerCase();
    const list = summary?.progress ?? [];
    if (!q) return list;
    return list.filter((item) => item.name.toLowerCase().includes(q));
  }, [summary?.progress, progressSearch]);

  const selectedProgress = useMemo(() => {
    if (progressList.length === 0) return null;
    return (
      progressList.find((p) => p.name === selectedProgressName) ?? progressList[0] ?? null
    );
  }, [progressList, selectedProgressName]);

  // Volume derived data
  const volumeRows = summary?.volume ?? [];
  const totalWeeksCount = volumeRows[0]?.weeks.length ?? 0;
  const activeWeekIdx = Math.max(0, totalWeeksCount - 1 - weekOffset);
  const activeWeekLabel = volumeRows[0]?.weeks[activeWeekIdx]?.weekLabel ?? '';
  const maxVolumeSets = useMemo(() => {
    let max = 1;
    for (const row of volumeRows) {
      const sets = row.weeks[activeWeekIdx]?.sets ?? row.thisWeekSets;
      max = Math.max(max, sets, row.avgWeeklySets);
    }
    return max;
  }, [volumeRows, activeWeekIdx]);

  // Weight derived data
  const allWeighIns = summary?.weighIns ?? [];
  const todayWeighIn = useMemo(
    () => allWeighIns.find((w) => w.date === summary?.today) ?? null,
    [allWeighIns, summary?.today],
  );
  const filteredWeighIns = useMemo(() => {
    if (weightRange === 'all' || allWeighIns.length === 0) return allWeighIns;
    const days = Number.parseInt(weightRange, 10);
    const todayMs = Date.parse(`${summary?.today ?? localTodayIso()}T00:00:00Z`);
    const cutoffMs = todayMs - days * 86_400_000;
    return allWeighIns.filter((w) => Date.parse(`${w.date}T00:00:00Z`) >= cutoffMs);
  }, [allWeighIns, weightRange, summary?.today]);

  const weightKpis = useMemo(() => {
    if (allWeighIns.length === 0) return null;
    const latest = allWeighIns[allWeighIns.length - 1]!;
    const prev7 =
      allWeighIns.length >= 2
        ? allWeighIns[Math.max(0, allWeighIns.length - 8)]!
        : latest;
    const delta = Number((latest.trend - prev7.trend).toFixed(2));
    return {
      current: latest.weight,
      trend: latest.trend,
      weeklyChange: delta,
      bodyFatPct: latest.bodyFatPct,
    };
  }, [allWeighIns]);

  const handleLogWeightSubmit = async (e?: React.FormEvent, forceReplace = false) => {
    e?.preventDefault();
    const parsedWeight = Number.parseFloat(weighWeight.replace(',', '.'));
    if (!Number.isFinite(parsedWeight) || parsedWeight <= 0) return;
    if (todayWeighIn && !forceReplace) {
      setConfirmReplaceToday(true);
      return;
    }
    const parsedFat = Number.parseFloat(weighFat.replace(',', '.'));
    setBusy(true);
    setErrorMsg(null);
    setConfirmReplaceToday(false);
    try {
      const res = await logGymWeight({
        weight: parsedWeight,
        bodyFatPct: Number.isFinite(parsedFat) && parsedFat > 0 ? parsedFat : undefined,
        note: weighNote.trim() || undefined,
      });
      if (res?.ok) {
        setWeighWeight('');
        setWeighFat('');
        setWeighNote('');
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  // Catalog derived data
  const exerciseMedia = summary?.exerciseMedia;
  const catalogSource = useMemo<CatalogRow[]>(
    () =>
      (fullCatalog?.rows ?? summary?.catalog ?? []).map((item: CatalogRow) =>
        item.media && item.media.length > 0
          ? item
          : {
              ...item,
              media: findExerciseNoteMedia(
                exerciseMedia,
                item.matchNames ?? [item.name],
                item.id,
              ),
            },
      ),
    [fullCatalog?.rows, summary?.catalog, exerciseMedia],
  );
  // The filter chips: the full catalog's muscle groups and equipment (ids, labels in the view's
  // language), else the values of the stand-in rows.
  const allCatalogMuscles = useMemo<GymExerciseFacetDto[]>(() => {
    if (fullCatalog) return fullCatalog.muscles;
    const set = new Set<string>();
    for (const item of catalogSource) {
      for (const m of item.primaryMuscles) set.add(m);
    }
    return Array.from(set)
      .sort()
      .map((m) => ({ id: m, label: m, count: 0 }));
  }, [fullCatalog, catalogSource]);

  const allCatalogEquipment = useMemo<GymExerciseFacetDto[]>(() => {
    if (fullCatalog) return fullCatalog.equipment;
    const set = new Set<string>();
    for (const item of catalogSource) {
      if (item.equipment) set.add(item.equipment);
    }
    return Array.from(set)
      .sort()
      .map((eq) => ({ id: eq, label: eq, count: 0 }));
  }, [fullCatalog, catalogSource]);

  const filteredCatalog = useMemo(() => {
    // The shell already searched and filtered the full catalog (diacritics, aliases, ids).
    if (fullCatalog) return catalogSource;
    const q = catalogSearch.trim().toLowerCase();
    return catalogSource.filter((item) => {
      if (
        q &&
        !item.name.toLowerCase().includes(q) &&
        !item.primaryMuscles.some((m) => m.toLowerCase().includes(q)) &&
        !item.equipment.toLowerCase().includes(q)
      ) {
        return false;
      }
      if (
        catalogMuscles.length > 0 &&
        !catalogMuscles.some((m) => item.primaryMuscles.includes(m))
      ) {
        return false;
      }
      if (catalogEquipment.length > 0 && !catalogEquipment.includes(item.equipment)) {
        return false;
      }
      return true;
    });
  }, [fullCatalog, catalogSource, catalogSearch, catalogMuscles, catalogEquipment]);
  const catalogTotal = fullCatalog ? fullCatalog.total : filteredCatalog.length;

  const handleCatalogAddToday = async (item: GymCatalogExerciseDto) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const res = await logGymSet({
        exercise: item.name,
        reps: 10,
        setsCount: 3,
        done: false,
      });
      if (res?.ok) {
        pushToast({
          id: `gym-catalog-${Date.now()}`,
          message: t('gymCatalogAddedToast', { exercise: item.name }),
          tone: 'success',
          actionLabel: t('gymCatalogShow'),
          onAction: () => setActiveTab('today'),
        });
        setActiveTab('today');
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  if (pluginDisabled && gymExtension) {
    return (
      <div className="view-container view-container--wide gym-view" data-testid="gym-view">
        <div className="habits-empty-wrap" data-testid="gym-plugin-disabled">
          <EmptyState message={t('gymPluginDisabled')} />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="gym-plugin-enable-btn"
            onClick={() => {
              void toggleExtension(gymExtension.id, true).catch((err) => {
                setErrorMsg(err instanceof Error ? err.message : String(err));
              });
            }}
          >
            {t('gymPluginEnable')}
          </Button>
        </div>
      </div>
    );
  }

  const restProgressPct =
    restDuration > 0 ? Math.min(100, Math.max(0, (restRemaining / restDuration) * 100)) : 0;

  return (
    <div className="view-container view-container--wide gym-view" data-testid="gym-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navGym')}</h1>
          <p className="view-subtitle">{summary?.today ?? ''}</p>
        </div>
        <div className="gym-header-actions">
          <SegmentedControl<GymUnit>
            role="radiogroup"
            className="gym-unit-toggle"
            testIdPrefix="gym-unit"
            ariaLabel={t('gymUnitAria')}
            value={activeUnit}
            onChange={(next) => void handleUnitChange(next)}
            options={[
              { value: 'kg', label: 'kg' },
              { value: 'lb', label: 'lb' },
            ]}
          />
          {hasTodayWorkout ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              data-testid="gym-finish-workout-btn"
              disabled={busy}
              icon={<Check size={14} />}
              onClick={() => void handleFinishWorkout()}
            >
              {t('gymFinishWorkout')}
            </Button>
          ) : (
            <Button
              type="button"
              variant="primary"
              size="sm"
              data-testid="gym-start-workout-btn"
              icon={<Play size={14} />}
              onClick={() => {
                setActiveTab('today');
                setShowAddExerciseForm(true);
                queueMicrotask(() => logExerciseRef.current?.focus());
              }}
            >
              {t('gymStartWorkout')}
            </Button>
          )}
        </div>
      </header>

      <div className="suite-toolbar">
        <SegmentedControl<GymTab>
          role="tablist"
          className="gym-tabs"
          testIdPrefix="gym-tab"
          ariaLabel={t('navGym')}
          value={activeTab}
          onChange={setActiveTab}
          options={[
            { value: 'today', label: t('gymTabToday') },
            { value: 'progress', label: t('gymTabProgress') },
            { value: 'volume', label: t('gymTabVolume') },
            { value: 'weight', label: t('gymTabWeight') },
            { value: 'catalog', label: t('gymTabCatalog') },
          ]}
        />
      </div>

      {errorMsg ? (
        <div className="suite-banner suite-banner--danger" role="alert">
          <span>{errorMsg}</span>
          <Button type="button" variant="ghost" size="sm" onClick={() => void refresh()}>
            {t('commonRetry')}
          </Button>
        </div>
      ) : null}

      {restState !== 'idle' ? (
        <div
          className={`gym-rest gym-rest--${restState}`}
          data-testid="gym-rest-bar"
          aria-label={t('gymRestAria')}
        >
          <div className="gym-rest__time voice-meta" role="timer" aria-live="off" data-testid="gym-rest-time">
            <Timer size={16} aria-hidden="true" />
            <span>{fmtTimer(restRemaining)}</span>
            {restState === 'paused' ? (
              <span className="settings-field-desc">{t('gymRestPaused')}</span>
            ) : restState === 'done' ? (
              <span className="settings-field-desc">{t('gymRestDone')}</span>
            ) : null}
          </div>

          <div className="gym-rest__presets">
            {REST_PRESETS.map((sec) => (
              <button
                key={sec}
                type="button"
                className={`b-chip b-chip--interactive ${restPreset === sec ? 'b-chip--active' : ''}`.trim()}
                data-testid={`gym-rest-preset-${sec}`}
                aria-pressed={restPreset === sec}
                onClick={() => {
                  startRestTimer(sec);
                  void setGymRest(sec).catch((err) => {
                    setErrorMsg(err instanceof Error ? err.message : String(err));
                  });
                }}
              >
                {t('gymRestPresetSeconds', { count: sec })}
              </button>
            ))}
          </div>

          <div className="gym-rest__controls">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="gym-rest-add30"
              onClick={addRest30}
            >
              {t('gymRestAdd30')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="gym-rest-pause"
              aria-label={restState === 'running' ? t('gymRestPause') : t('gymRestResume')}
              icon={restState === 'running' ? <Pause size={14} /> : <Play size={14} />}
              onClick={toggleRestPause}
            />
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="gym-rest-reset"
              aria-label={t('gymRestReset')}
              icon={<RotateCcw size={14} />}
              onClick={resetRestTimer}
            />
          </div>

          <div className="gym-rest__progress" style={{ width: `${restProgressPct}%` }} />
          <span className="sr-only" role="status" data-testid="gym-rest-status">
            {restState === 'done' ? t('gymRestDone') : restState === 'paused' ? t('gymRestPaused') : ''}
          </span>
        </div>
      ) : null}

      {/* ---- TAB 1: TODAY ------------------------------------------------------------------ */}
      {activeTab === 'today' ? (
        <div className="gym-today" data-testid="gym-today" role="tabpanel" aria-label={t('gymTabToday')}>
          {!hasTodayWorkout ? (
            <>
              <div data-testid="gym-today-empty">
                <EmptyState message={t('gymTodayEmpty')} />
              </div>

              <div className="gym-start">
                <section className="gym-panel-card">
                  <h2 className="suite-section-title">{t('gymStartFromPlan')}</h2>
                  {(summary?.plans ?? []).length === 0 ? (
                    <p className="settings-field-desc">{t('gymPlanNone')}</p>
                  ) : (
                    <div className="gym-plan-list" data-testid="gym-plan-list">
                      {(summary?.plans ?? []).map((plan) => {
                        const expanded = expandedPlanId === plan.pageId;
                        return (
                          <div
                            key={plan.pageId}
                            className="gym-plan"
                            data-testid={`gym-plan-${plan.pageId}`}
                          >
                            <button
                              type="button"
                              className="gym-plan__head gym-catalog__row-btn"
                              aria-expanded={expanded}
                              onClick={() =>
                                setExpandedPlanId(expanded ? null : plan.pageId)
                              }
                            >
                              <div>
                                <strong>{plan.title}</strong>
                                <div className="settings-field-desc">
                                  {tp('gymPlanMeta', plan.exercises.length, { when: `${plan.restSeconds}s` })}
                                </div>
                              </div>
                              {expanded ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
                            </button>

                            {expanded ? (
                              <div className="gym-plan__exercises">
                                {plan.exercises.map((ex, idx) => (
                                  <div key={`${ex.name}-${idx}`} className="gym-plan__ex-row">
                                    <span>
                                      {ex.name} ·{' '}
                                      <span className="voice-meta">
                                        {formatGymPlanExerciseMeta(ex, activeUnit)}
                                      </span>
                                    </span>
                                    {ex.progressionStep > 0 && ex.suggestedWeight != null ? (
                                      <Badge className="gym-plan__bump">
                                        <ArrowUp size={10} aria-hidden="true" />{' '}
                                        {t('gymPlanBump', {
                                          delta: fmtNum(ex.progressionStep),
                                          unit: activeUnit,
                                        })}
                                      </Badge>
                                    ) : null}
                                  </div>
                                ))}
                              </div>
                            ) : null}

                            <div>
                              <Button
                                type="button"
                                variant="secondary"
                                size="sm"
                                data-testid={`gym-plan-start-${plan.pageId}`}
                                disabled={busy}
                                onClick={() => void handleStartPlan(plan.pageId)}
                              >
                                {t('gymPlanStart')}
                              </Button>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </section>

                <section className="gym-panel-card">
                  <h2 className="suite-section-title">{t('gymLogExercise')}</h2>
                  <form
                    className="gym-log-form"
                    data-testid="gym-log-form"
                    onSubmit={(e) => void handleLogExerciseSubmit(e)}
                  >
                    <div className="suite-field-group">
                      <label htmlFor="gym-log-exercise" className="suite-field-label">
                        {t('gymFieldExercise')}
                      </label>
                      <input
                        ref={logExerciseRef}
                        id="gym-log-exercise"
                        type="text"
                        list="gym-catalog-datalist"
                        className="b-field"
                        data-testid="gym-log-exercise"
                        value={logExercise}
                        onChange={(e) => setLogExercise(e.target.value)}
                        placeholder={t('gymFieldExercise')}
                      />
                    </div>
                    <div className="gym-log-form__grid">
                      <div className="suite-field-group">
                        <label
                          htmlFor="gym-log-weight"
                          className="suite-field-label"
                          title={`${t('gymFieldWeight')} (${activeUnit})`}
                        >
                          {t('gymFieldWeight')} ({activeUnit})
                        </label>
                        <input
                          id="gym-log-weight"
                          type="text"
                          inputMode="decimal"
                          className="b-field voice-meta"
                          data-testid="gym-log-weight"
                          value={logWeight}
                          onChange={(e) => setLogWeight(e.target.value)}
                        />
                      </div>
                      <div className="suite-field-group">
                        <label
                          htmlFor="gym-log-reps"
                          className="suite-field-label"
                          title={t('gymFieldReps')}
                        >
                          {t('gymFieldReps')}
                        </label>
                        <input
                          id="gym-log-reps"
                          type="number"
                          min={1}
                          className="b-field voice-meta"
                          data-testid="gym-log-reps"
                          value={logReps}
                          onChange={(e) => setLogReps(e.target.value)}
                        />
                      </div>
                      <div className="suite-field-group">
                        <label
                          htmlFor="gym-log-sets"
                          className="suite-field-label"
                          title={t('gymFieldSets')}
                        >
                          {t('gymFieldSets')}
                        </label>
                        <input
                          id="gym-log-sets"
                          type="number"
                          min={1}
                          className="b-field voice-meta"
                          data-testid="gym-log-sets"
                          value={logSets}
                          onChange={(e) => setLogSets(e.target.value)}
                        />
                      </div>
                    </div>
                    <div>
                      <Button
                        type="submit"
                        variant="secondary"
                        size="sm"
                        data-testid="gym-log-submit"
                        disabled={busy || !logExercise.trim()}
                      >
                        {t('commonSave')}
                      </Button>
                    </div>
                  </form>
                </section>
              </div>
            </>
          ) : (
            <div className="gym-plan-list">
              {todayWorkouts.map((workout, wIdx) => (
                <section
                  key={`${workout.pageId}-${wIdx}`}
                  className="gym-workout"
                  data-testid={`gym-workout-${wIdx}`}
                >
                  <div className="gym-workout__head">
                    <div>
                      <strong>{workout.planName || workout.title}</strong>
                      <div className="settings-field-desc voice-meta">
                        {tp('gymVolumeSets', workout.totalSets)} ·{' '}
                        {fmtNum(workout.totalVolume)} {activeUnit}
                      </div>
                    </div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid={`gym-workout-open-journal-${wIdx}`}
                      icon={<ExternalLink size={14} />}
                      onClick={() =>
                        void openPage(workout.pageId, {
                          title: t('navGym'),
                          target: { destination: 'gym' },
                        })
                      }
                    >
                      {t('gymOpenInJournal')}
                    </Button>
                  </div>

                  {workout.exercises.map((ex, exIdx) => {
                    const expanded = expandedExerciseId === ex.id;
                    const rows = getExerciseSets(ex);
                    const prEntry = summary?.progress?.find((p) => p.name === ex.name);
                    const isPr = Boolean(
                      prEntry &&
                        ex.est1rm != null &&
                        ex.est1rm > 0 &&
                        ex.est1rm >= prEntry.pr1rm - 0.1,
                    );
                    const exPictures = ex.pictures ?? [];
                    const exMedia = ex.media ?? [];
                    const hasMedia = exPictures.length > 0 || exMedia.length > 0;
                    const mediaOpen = hasMedia && mediaOpenIds.has(ex.id);
                    const hasVideo = exMedia.some((m) => m.kind === 'video' && !m.missing);

                    return (
                      <div key={ex.id}>
                        {exIdx > 0 ? <div className="sheet-divider" /> : null}
                        <div
                          className={`gym-exercise ${ex.done ? 'gym-exercise--done' : ''}`.trim()}
                          data-testid={`gym-exercise-${ex.id}`}
                        >
                          <div className="gym-exercise__top">
                            <div className="gym-exercise__left">
                              <button
                                type="button"
                                role="checkbox"
                                aria-checked={ex.done}
                                aria-label={ex.name}
                                className="task-check-btn"
                                data-testid={`gym-exercise-check-${ex.id}`}
                                onClick={() => void handleToggleExercise(ex)}
                              >
                                <span
                                  className={`task-box ${ex.done ? 'task-box--done' : ''}`.trim()}
                                >
                                  {ex.done ? <Check size={12} strokeWidth={2.5} /> : null}
                                </span>
                              </button>
                              <button
                                type="button"
                                className="habit-row__title"
                                data-testid={`gym-exercise-toggle-${ex.id}`}
                                aria-expanded={expanded}
                                onClick={() =>
                                  setExpandedExerciseId(expanded ? null : ex.id)
                                }
                              >
                                {ex.name}
                              </button>
                              {isPr ? (
                                <Badge title={t('gymPrAria')}>
                                  <Trophy size={11} aria-hidden="true" /> {t('gymPrBadge')}
                                </Badge>
                              ) : null}
                              {hasMedia ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  className={`gym-exercise__media-toggle ${mediaOpen ? 'gym-exercise__media-toggle--open' : ''}`.trim()}
                                  data-testid={`gym-exercise-media-toggle-${ex.id}`}
                                  aria-expanded={mediaOpen}
                                  aria-label={t(mediaOpen ? 'gymMediaHide' : 'gymMediaShow', {
                                    exercise: ex.name,
                                  })}
                                  title={t(mediaOpen ? 'gymMediaHide' : 'gymMediaShow', {
                                    exercise: ex.name,
                                  })}
                                  icon={hasVideo ? <Film size={15} /> : <ImageIcon size={15} />}
                                  onClick={() =>
                                    setMediaOpenIds((prev) => {
                                      const next = new Set(prev);
                                      if (next.has(ex.id)) next.delete(ex.id);
                                      else next.add(ex.id);
                                      return next;
                                    })
                                  }
                                />
                              ) : null}
                            </div>

                            <span className="gym-exercise__summary voice-meta">
                              {ex.rawSummary ||
                                t('gymSetsSummary', {
                                  sets: rows.length,
                                  reps: ex.lastReps ?? 0,
                                  weight: fmtNum(ex.lastWeight ?? 0),
                                  unit: activeUnit,
                                })}
                            </span>
                          </div>

                          {mediaOpen ? (
                            <div
                              className="gym-exercise__media"
                              data-testid={`gym-exercise-media-${ex.id}`}
                            >
                              <ExerciseMedia
                                compact
                                name={ex.name}
                                pictures={exPictures}
                                media={exMedia}
                                testIdPrefix={`gym-exercise-media-${ex.id}-gallery`}
                              />
                            </div>
                          ) : null}

                          {expanded ? (
                            <>
                              <div className="gym-exercise__sets">
                                {rows.map((setRow, sIdx) => {
                                  const setNum = sIdx + 1;
                                  const weightDecKey = stepActionKey(ex.id, sIdx, 'weight', 'dec');
                                  const weightIncKey = stepActionKey(ex.id, sIdx, 'weight', 'inc');
                                  const repsDecKey = stepActionKey(ex.id, sIdx, 'reps', 'dec');
                                  const repsIncKey = stepActionKey(ex.id, sIdx, 'reps', 'inc');
                                  const weightDecBusy = busyStepKeys.has(weightDecKey);
                                  const weightIncBusy = busyStepKeys.has(weightIncKey);
                                  const repsDecBusy = busyStepKeys.has(repsDecKey);
                                  const repsIncBusy = busyStepKeys.has(repsIncKey);
                                  return (
                                    <div
                                      key={setNum}
                                      className="gym-set"
                                      data-testid={`gym-set-${ex.id}-${setNum}`}
                                    >
                                      <span className="gym-set__index voice-meta">#{setNum}</span>
                                      <div
                                        className="suite-stepper"
                                        role="spinbutton"
                                        aria-valuenow={setRow.weight}
                                        aria-valuemin={0}
                                        aria-label={`${t('gymFieldWeight')}, ${t('gymSetAria', { n: setNum, exercise: ex.name })}`}
                                      >
                                        <button
                                          type="button"
                                          className="suite-stepper__btn"
                                          data-testid={`gym-set-weight-dec-${ex.id}-${setNum}`}
                                          disabled={weightDecBusy}
                                          aria-busy={weightDecBusy || undefined}
                                          onClick={() =>
                                            updateLocalSet(
                                              ex,
                                              sIdx,
                                              {
                                                weight: Math.max(0, setRow.weight - weightStep),
                                              },
                                              { stepKey: weightDecKey },
                                            )
                                          }
                                        >
                                          <Minus size={13} />
                                        </button>
                                        <span
                                          className="suite-stepper__value voice-meta"
                                          data-testid={`gym-set-weight-${ex.id}-${setNum}`}
                                        >
                                          {fmtNum(setRow.weight)} {activeUnit}
                                        </span>
                                        <button
                                          type="button"
                                          className="suite-stepper__btn"
                                          data-testid={`gym-set-weight-inc-${ex.id}-${setNum}`}
                                          disabled={weightIncBusy}
                                          aria-busy={weightIncBusy || undefined}
                                          onClick={() =>
                                            updateLocalSet(
                                              ex,
                                              sIdx,
                                              {
                                                weight: setRow.weight + weightStep,
                                              },
                                              { stepKey: weightIncKey },
                                            )
                                          }
                                        >
                                          <Plus size={13} />
                                        </button>
                                      </div>

                                      <div
                                        className="suite-stepper"
                                        role="spinbutton"
                                        aria-valuenow={setRow.reps}
                                        aria-valuemin={1}
                                        aria-label={`${t('gymFieldReps')}, ${t('gymSetAria', { n: setNum, exercise: ex.name })}`}
                                      >
                                        <button
                                          type="button"
                                          className="suite-stepper__btn"
                                          data-testid={`gym-set-reps-dec-${ex.id}-${setNum}`}
                                          disabled={repsDecBusy}
                                          aria-busy={repsDecBusy || undefined}
                                          onClick={() =>
                                            updateLocalSet(
                                              ex,
                                              sIdx,
                                              {
                                                reps: Math.max(1, setRow.reps - 1),
                                              },
                                              { stepKey: repsDecKey },
                                            )
                                          }
                                        >
                                          <Minus size={13} />
                                        </button>
                                        <span
                                          className="suite-stepper__value voice-meta"
                                          data-testid={`gym-set-reps-${ex.id}-${setNum}`}
                                        >
                                          × {setRow.reps}
                                        </span>
                                        <button
                                          type="button"
                                          className="suite-stepper__btn"
                                          data-testid={`gym-set-reps-inc-${ex.id}-${setNum}`}
                                          disabled={repsIncBusy}
                                          aria-busy={repsIncBusy || undefined}
                                          onClick={() =>
                                            updateLocalSet(
                                              ex,
                                              sIdx,
                                              {
                                                reps: setRow.reps + 1,
                                              },
                                              { stepKey: repsIncKey },
                                            )
                                          }
                                        >
                                          <Plus size={13} />
                                        </button>
                                      </div>

                                      <button
                                        type="button"
                                        role="checkbox"
                                        aria-checked={setRow.done}
                                        aria-label={t('gymSetAria', {
                                          n: setNum,
                                          exercise: ex.name,
                                        })}
                                        className="task-check-btn"
                                        data-testid={`gym-set-check-${ex.id}-${setNum}`}
                                        onClick={() => {
                                          const nextDone = !setRow.done;
                                          updateLocalSet(
                                            ex,
                                            sIdx,
                                            { done: nextDone },
                                            { immediate: true },
                                          );
                                          if (nextDone && autoRest) {
                                            startRestTimer(workout.restSeconds || restPreset);
                                          }
                                        }}
                                      >
                                        <span
                                          className={`task-box ${setRow.done ? 'task-box--done' : ''}`.trim()}
                                        >
                                          {setRow.done ? <Check size={12} strokeWidth={2.5} /> : null}
                                        </span>
                                      </button>
                                    </div>
                                  );
                                })}
                              </div>

                              <div className="gym-exercise__footer">
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  data-testid={`gym-add-set-${ex.id}`}
                                  disabled={busy}
                                  icon={<Plus size={13} />}
                                  onClick={() => void handleAddSet(ex)}
                                >
                                  {t('gymAddSet')}
                                </Button>
                                <button
                                  type="button"
                                  className={`b-chip b-chip--interactive ${autoRest ? 'b-chip--active' : ''}`.trim()}
                                  data-testid="gym-auto-rest-toggle"
                                  aria-pressed={autoRest}
                                  onClick={() => setAutoRest((v) => !v)}
                                >
                                  <Timer size={12} aria-hidden="true" />
                                  <span>{t('gymAutoRest')}</span>
                                </button>
                              </div>
                            </>
                          ) : null}
                        </div>
                      </div>
                    );
                  })}

                  <div className="sheet-divider" />
                  <div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid="gym-add-exercise-btn"
                      icon={<Plus size={14} />}
                      onClick={() => setShowAddExerciseForm((v) => !v)}
                    >
                      {t('gymAddExercise')}
                    </Button>
                  </div>

                  {showAddExerciseForm ? (
                    <form
                      className="gym-log-form"
                      data-testid="gym-log-form"
                      onSubmit={(e) => void handleLogExerciseSubmit(e)}
                    >
                      <input
                        ref={logExerciseRef}
                        type="text"
                        list="gym-catalog-datalist"
                        className="b-field"
                        data-testid="gym-log-exercise"
                        placeholder={t('gymFieldExercise')}
                        value={logExercise}
                        onChange={(e) => setLogExercise(e.target.value)}
                      />
                      <div className="gym-log-form__grid">
                        <input
                          type="text"
                          inputMode="decimal"
                          className="b-field voice-meta"
                          data-testid="gym-log-weight"
                          placeholder={`${t('gymFieldWeight')} (${activeUnit})`}
                          value={logWeight}
                          onChange={(e) => setLogWeight(e.target.value)}
                        />
                        <input
                          type="number"
                          min={1}
                          className="b-field voice-meta"
                          data-testid="gym-log-reps"
                          placeholder={t('gymFieldReps')}
                          value={logReps}
                          onChange={(e) => setLogReps(e.target.value)}
                        />
                        <input
                          type="number"
                          min={1}
                          className="b-field voice-meta"
                          data-testid="gym-log-sets"
                          placeholder={t('gymFieldSets')}
                          value={logSets}
                          onChange={(e) => setLogSets(e.target.value)}
                        />
                      </div>
                      <div>
                        <Button
                          type="submit"
                          variant="secondary"
                          size="sm"
                          data-testid="gym-log-submit"
                          disabled={busy || !logExercise.trim()}
                        >
                          {t('commonSave')}
                        </Button>
                      </div>
                    </form>
                  ) : null}
                </section>
              ))}
            </div>
          )}

          <datalist id="gym-catalog-datalist">
            {catalogSource.map((item) => (
              <option key={item.id} value={item.name}>
                {item.name}
              </option>
            ))}
          </datalist>
        </div>
      ) : null}

      {/* ---- TAB 2: PROGRESS --------------------------------------------------------------- */}
      {activeTab === 'progress' ? (
        <div
          className="gym-progress"
          data-testid="gym-progress"
          role="tabpanel"
          aria-label={t('gymTabProgress')}
        >
          {(summary?.progress ?? []).length === 0 ? (
            <EmptyState message={t('gymProgressEmpty')} />
          ) : (
            <>
              <div className="gym-progress__list">
                <input
                  ref={progressSearchRef}
                  type="search"
                  className="b-field b-field--page b-field--capsule"
                  data-testid="gym-progress-search"
                  placeholder={t('gymProgressSearch')}
                  value={progressSearch}
                  onChange={(e) => setProgressSearch(e.target.value)}
                />
                {progressList.map((item) => {
                  const active = selectedProgress?.name === item.name;
                  return (
                    <button
                      key={item.name}
                      type="button"
                      className={`gym-progress__item ${active ? 'gym-progress__item--active' : ''}`.trim()}
                      data-testid={`gym-progress-exercise-${slugify(item.name)}`}
                      onClick={() => setSelectedProgressName(item.name)}
                    >
                      <div>
                        <div>{item.name}</div>
                        <div className="settings-field-desc voice-meta">
                          {t('gym1rmApprox', {
                            value: fmtNum(item.pr1rm),
                            unit: activeUnit,
                          })}
                        </div>
                      </div>
                      {item.prWeight > 0 ? <Badge>{t('gymPrBadge')}</Badge> : null}
                    </button>
                  );
                })}
              </div>

              {selectedProgress ? (
                <div className="gym-progress__detail">
                  <div className="suite-kpi-strip">
                    <div className="suite-kpi">
                      <span className="suite-kpi__label">{t('gymKpiRecord')}</span>
                      <span className="suite-kpi__value voice-meta" data-testid="gym-progress-pr">
                        {fmtNum(selectedProgress.prWeight)} {activeUnit}
                      </span>
                    </div>
                    <div className="suite-kpi">
                      <span className="suite-kpi__label">{t('gymKpi1rm')}</span>
                      <span className="suite-kpi__value voice-meta" data-testid="gym-progress-1rm">
                        {fmtNum(selectedProgress.pr1rm)} {activeUnit}
                      </span>
                    </div>
                    <div className="suite-kpi">
                      <span className="suite-kpi__label">{t('gymKpiSessions')}</span>
                      <span className="suite-kpi__value voice-meta">
                        {selectedProgress.sessions}
                      </span>
                    </div>
                  </div>

                  <div className="gym-panel-card">
                    <h2 className="suite-section-title">{selectedProgress.name}</h2>
                    {selectedProgress.history.length < 2 ? (
                      <p className="settings-field-desc">{t('gymChartNotEnoughData')}</p>
                    ) : (
                      <svg
                        className="gym-chart"
                        data-testid="gym-progress-chart"
                        viewBox="0 0 560 220"
                        width="100%"
                        height="220"
                        role="img"
                        aria-label={`${selectedProgress.name} — ${t('gymKpi1rm')}`}
                      >
                        {(() => {
                          const pts = selectedProgress.history;
                          const vals = pts.map((p) => p.est1rm);
                          const minV = Math.min(...vals) * 0.9;
                          const maxV = Math.max(...vals, minV + 1) * 1.05;
                          const coords = pts.map((p, i) => {
                            const x = 36 + (i / Math.max(1, pts.length - 1)) * 490;
                            const y = 185 - ((p.est1rm - minV) / (maxV - minV)) * 150;
                            return { x, y, p };
                          });
                          const d = coords
                            .map((c, i) => `${i === 0 ? 'M' : 'L'} ${c.x} ${c.y}`)
                            .join(' ');
                          const max1rm = Math.max(...vals);
                          return (
                            <>
                              {[0.25, 0.5, 0.75].map((ratio) => (
                                <line
                                  key={ratio}
                                  x1={32}
                                  x2={536}
                                  y1={185 - ratio * 150}
                                  y2={185 - ratio * 150}
                                  className="gym-weight-chart__stem"
                                />
                              ))}
                              <path d={d} className="gym-chart__line" />
                              {coords.map(({ x, y, p }) => {
                                const isPr = Math.abs(p.est1rm - max1rm) < 0.05;
                                return (
                                  <g key={p.date}>
                                    <title>
                                      {`${p.date} · ${p.summary} · ${t('gym1rmApprox', { value: fmtNum(p.est1rm), unit: activeUnit })}`}
                                    </title>
                                    <circle
                                      cx={x}
                                      cy={y}
                                      r={isPr ? 6 : 4}
                                      className={
                                        isPr ? 'gym-chart__dot--pr' : 'gym-chart__dot'
                                      }
                                    />
                                    {isPr ? (
                                      <text
                                        x={x}
                                        y={Math.max(16, y - 10)}
                                        textAnchor="middle"
                                        fontSize="10"
                                        fill="currentColor"
                                      >
                                        PR {fmtNum(p.est1rm)} {activeUnit}
                                      </text>
                                    ) : null}
                                    <text
                                      x={x}
                                      y={208}
                                      textAnchor="middle"
                                      fontSize="10"
                                      fill="currentColor"
                                      opacity={0.65}
                                    >
                                      {p.date.slice(5)}
                                    </text>
                                  </g>
                                );
                              })}
                            </>
                          );
                        })()}
                      </svg>
                    )}
                  </div>

                  <div className="gym-panel-card gym-history" data-testid="gym-progress-history">
                    <h3 className="suite-section-title">{t('gymHistoryTitle')}</h3>
                    {[...selectedProgress.history].reverse().map((pt) => (
                      <div
                        key={pt.date}
                        className="gym-weight-entry"
                        data-testid={`gym-progress-session-${pt.date}`}
                      >
                        <span className="voice-meta">{pt.date}</span>
                        <span>{pt.summary}</span>
                        <span className="voice-meta">
                          {t('gym1rmApprox', { value: fmtNum(pt.est1rm), unit: activeUnit })}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}
            </>
          )}
        </div>
      ) : null}

      {/* ---- TAB 3: VOLUME ----------------------------------------------------------------- */}
      {activeTab === 'volume' ? (
        <div
          className="gym-volume"
          data-testid="gym-volume"
          role="tabpanel"
          aria-label={t('gymTabVolume')}
        >
          {volumeRows.length === 0 ? (
            <EmptyState message={t('gymVolumeEmpty')} />
          ) : (
            <>
              <div className="habits-month-pager">
                <div className="habits-month-pager__nav">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="gym-volume-week-prev"
                    disabled={activeWeekIdx <= 0}
                    icon={<ChevronLeft size={16} />}
                    onClick={() =>
                      setWeekOffset((o) => Math.min(Math.max(0, totalWeeksCount - 1), o + 1))
                    }
                  />
                  <h2 className="habits-month-pager__title voice-meta">
                    {t('gymVolumeWeek', {
                      week: activeWeekLabel || '—',
                      range: `${totalWeeksCount - weekOffset}/${totalWeeksCount}`,
                    })}
                  </h2>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="gym-volume-week-next"
                    disabled={weekOffset <= 0}
                    icon={<ChevronRight size={16} />}
                    onClick={() => setWeekOffset((o) => Math.max(0, o - 1))}
                  />
                </div>
              </div>

              {volumeRows.map((row) => {
                const wk = row.weeks[activeWeekIdx];
                const sets = wk?.sets ?? row.thisWeekSets;
                const vol = wk?.volume ?? row.thisWeekVolume;
                const pct = Math.min(100, Math.round((sets / Math.max(1, maxVolumeSets)) * 100));
                const avgPct = Math.min(
                  100,
                  Math.round((row.avgWeeklySets / Math.max(1, maxVolumeSets)) * 100),
                );
                const deltaPct =
                  row.avgWeeklySets > 0
                    ? Math.round(((sets - row.avgWeeklySets) / row.avgWeeklySets) * 100)
                    : 0;
                return (
                  <div
                    key={row.muscle}
                    className="gym-volume__row"
                    data-testid={`gym-volume-row-${slugify(row.muscle)}`}
                  >
                    <div className="gym-volume__row-head">
                      <strong>{row.muscle}</strong>
                      <div className="suite-inline-row">
                        <span className="voice-meta">
                          {tp('gymVolumeSets', sets)} · {fmtNum(vol)} {activeUnit}
                        </span>
                        <span className="gym-volume__delta voice-meta">
                          {deltaPct > 0 ? (
                            <ArrowUp size={12} aria-hidden="true" />
                          ) : deltaPct < 0 ? (
                            <ArrowDown size={12} aria-hidden="true" />
                          ) : (
                            <Minus size={12} aria-hidden="true" />
                          )}
                          {t('gymVolumeVsAvg', {
                            delta: `${deltaPct > 0 ? '+' : ''}${deltaPct}`,
                          })}
                        </span>
                      </div>
                    </div>
                    <div className="suite-meter" aria-hidden="true">
                      <div className="suite-meter__fill" style={{ width: `${pct}%` }} />
                      <div
                        className="gym-volume__avg-mark"
                        style={{
                          position: 'absolute',
                          top: 0,
                          bottom: 0,
                          left: `${avgPct}%`,
                          width: '2px',
                          background: 'var(--brulion-fg)',
                        }}
                      />
                    </div>
                  </div>
                );
              })}

              <section className="gym-panel-card">
                <h3 className="suite-section-title">{t('gymVolumeGridTitle')}</h3>
                <div className="gym-volume-grid" data-testid="gym-volume-grid">
                  <table className="gym-volume-grid__table">
                    <thead>
                      <tr>
                        <th aria-label={t('gymVolumeMuscleHeader')} />
                        {(volumeRows[0]?.weeks ?? []).map((w) => (
                          <th key={w.weekLabel} className="voice-meta">
                            {w.weekLabel}
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {volumeRows.map((row) => (
                        <tr key={row.muscle}>
                          <th>{row.muscle}</th>
                          {row.weeks.map((w) => {
                            const lvl =
                              w.sets <= 0
                                ? 0
                                : w.sets <= 4
                                  ? 1
                                  : w.sets <= 8
                                    ? 2
                                    : w.sets <= 12
                                      ? 3
                                      : 4;
                            const aria = tp('gymVolumeCellAria', w.sets, {
                              muscle: row.muscle,
                              week: w.weekLabel,
                              tonnage: fmtNum(w.volume),
                              unit: activeUnit,
                            });
                            return (
                              <td
                                key={w.weekLabel}
                                className={`gym-volume-grid__cell gym-volume-grid__cell--l${lvl} voice-meta`}
                                data-testid={`gym-volume-cell-${slugify(row.muscle)}-${w.weekLabel}`}
                                title={aria}
                                aria-label={aria}
                              >
                                {w.sets > 0 ? w.sets : ''}
                              </td>
                            );
                          })}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </section>
            </>
          )}
        </div>
      ) : null}

      {/* ---- TAB 4: WEIGHT ----------------------------------------------------------------- */}
      {activeTab === 'weight' ? (
        <div
          className="gym-weight gym-volume"
          data-testid="gym-weight"
          role="tabpanel"
          aria-label={t('gymTabWeight')}
        >
          <form
            className="gym-weighin"
            onSubmit={(e) => void handleLogWeightSubmit(e, false)}
          >
            <input
              type="text"
              inputMode="decimal"
              className="b-field voice-meta gym-weighin__num"
              data-testid="gym-weighin-weight"
              placeholder={`${t('gymWeighInWeight')} (${activeUnit})`}
              value={weighWeight}
              onChange={(e) => {
                setWeighWeight(e.target.value);
                setConfirmReplaceToday(false);
              }}
            />
            <input
              type="text"
              inputMode="decimal"
              className="b-field voice-meta gym-weighin__num"
              data-testid="gym-weighin-fat"
              placeholder={t('gymWeighInFat')}
              value={weighFat}
              onChange={(e) => setWeighFat(e.target.value)}
            />
            <input
              type="text"
              className="b-field gym-weighin__note"
              data-testid="gym-weighin-note"
              placeholder={t('gymWeighInNote')}
              value={weighNote}
              onChange={(e) => setWeighNote(e.target.value)}
            />
            <Button
              type="submit"
              variant="secondary"
              size="sm"
              data-testid="gym-weighin-submit"
              disabled={busy || !weighWeight.trim()}
            >
              {t('gymWeighInLog')}
            </Button>
          </form>

          {confirmReplaceToday && todayWeighIn ? (
            <div className="suite-banner suite-banner--info" role="status">
              <span>
                {t('gymWeighInReplace', {
                  value: fmtNum(todayWeighIn.weight),
                  unit: activeUnit,
                })}
              </span>
              <div className="suite-inline-row">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="gym-weighin-replace-confirm"
                  onClick={() => void handleLogWeightSubmit(undefined, true)}
                >
                  {t('commonSave')}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => setConfirmReplaceToday(false)}
                >
                  {t('commonCancel')}
                </Button>
              </div>
            </div>
          ) : null}

          {allWeighIns.length === 0 ? (
            <EmptyState message={t('gymWeightEmpty')} />
          ) : (
            <>
              {weightKpis ? (
                <div className="suite-kpi-strip">
                  <div className="suite-kpi">
                    <span className="suite-kpi__label">{t('gymWeightKpiCurrent')}</span>
                    <span className="suite-kpi__value voice-meta" data-testid="gym-weight-kpi-current">
                      {fmtNum(weightKpis.current)} {activeUnit}
                    </span>
                  </div>
                  <div className="suite-kpi">
                    <span className="suite-kpi__label">{t('gymWeightKpiTrend')}</span>
                    <span className="suite-kpi__value voice-meta" data-testid="gym-weight-kpi-trend">
                      {fmtNum(weightKpis.trend)} {activeUnit}
                    </span>
                  </div>
                  <div className="suite-kpi">
                    <span className="suite-kpi__label">{t('gymWeightKpiChange')}</span>
                    <span className="suite-kpi__value voice-meta" data-testid="gym-weight-kpi-change">
                      {t('gymWeightPerWeek', {
                        delta: `${weightKpis.weeklyChange > 0 ? '+' : ''}${fmtNum(weightKpis.weeklyChange)}`,
                        unit: activeUnit,
                      })}
                    </span>
                  </div>
                  {weightKpis.bodyFatPct != null ? (
                    <div className="suite-kpi">
                      <span className="suite-kpi__label">{t('gymWeighInFat')}</span>
                      <span className="suite-kpi__value voice-meta">
                        {fmtNum(weightKpis.bodyFatPct)}%
                      </span>
                    </div>
                  ) : null}
                </div>
              ) : null}

              <section className="gym-panel-card">
                <div className="gym-workout__head">
                  <span className="settings-field-desc">
                    ● {t('gymWeightLegendActual')} — {t('gymWeightLegendTrend')}
                  </span>
                  <SegmentedControl<WeightRange>
                    role="radiogroup"
                    testIdPrefix="gym-weight-range"
                    ariaLabel={t('gymTabWeight')}
                    value={weightRange}
                    onChange={setWeightRange}
                    options={[
                      { value: '30', label: t('gymWeightRange30') },
                      { value: '90', label: t('gymWeightRange90') },
                      { value: '365', label: t('gymWeightRangeYear') },
                      { value: 'all', label: t('gymWeightRangeAll') },
                    ]}
                  />
                </div>

                {filteredWeighIns.length >= 2 ? (
                  <svg
                    className="gym-chart"
                    data-testid="gym-weight-chart"
                    viewBox="0 0 560 240"
                    width="100%"
                    height="240"
                    role="img"
                    aria-label={t('gymTabWeight')}
                  >
                    {(() => {
                      const vals = filteredWeighIns.flatMap((w) => [w.weight, w.trend]);
                      const minV = Math.min(...vals) - 0.5;
                      const maxV = Math.max(...vals) + 0.5;
                      const span = Math.max(1, maxV - minV);
                      const pts = filteredWeighIns.map((w, idx) => {
                        const x = 36 + (idx / Math.max(1, filteredWeighIns.length - 1)) * 490;
                        const yActual = 200 - ((w.weight - minV) / span) * 165;
                        const yTrend = 200 - ((w.trend - minV) / span) * 165;
                        return { x, yActual, yTrend, w };
                      });
                      const trendPath = pts
                        .map((p, i) => `${i === 0 ? 'M' : 'L'} ${p.x} ${p.yTrend}`)
                        .join(' ');
                      return (
                        <>
                          {pts.map((p) => (
                            <line
                              key={`stem-${p.w.date}`}
                              x1={p.x}
                              x2={p.x}
                              y1={p.yActual}
                              y2={p.yTrend}
                              className="gym-weight-chart__stem"
                            />
                          ))}
                          <path d={trendPath} className="gym-weight-chart__trend" />
                          {pts.map((p) => (
                            <g key={p.w.date}>
                              <title>
                                {`${p.w.date}: ${fmtNum(p.w.weight)} ${activeUnit} (${t('gymWeightLegendTrend')} ${fmtNum(p.w.trend)} ${activeUnit})`}
                              </title>
                              <circle
                                cx={p.x}
                                cy={p.yActual}
                                r={3}
                                className="gym-weight-chart__dot"
                              />
                            </g>
                          ))}
                        </>
                      );
                    })()}
                  </svg>
                ) : (
                  <p className="settings-field-desc">{t('gymChartNotEnoughData')}</p>
                )}
              </section>

              <section className="gym-panel-card">
                <h3 className="suite-section-title">{t('gymWeightRecent')}</h3>
                <div className="gym-weight-list" data-testid="gym-weight-list">
                  {[...allWeighIns].reverse().map((w) => (
                    <div
                      key={w.date}
                      className="gym-weight-entry"
                      data-testid={`gym-weight-entry-${w.date}`}
                    >
                      <span className="voice-meta">{w.date}</span>
                      <span className="voice-meta">
                        <strong>
                          {fmtNum(w.weight)} {activeUnit}
                        </strong>{' '}
                        <span className="settings-field-desc">
                          ({t('gymWeightLegendTrend')} {fmtNum(w.trend)})
                        </span>
                      </span>
                      <span className="settings-field-desc">
                        {w.bodyFatPct != null ? `${fmtNum(w.bodyFatPct)}% ` : ''}
                        {w.note}
                      </span>
                    </div>
                  ))}
                </div>
              </section>
            </>
          )}
        </div>
      ) : null}

      {/* ---- TAB 5: CATALOG ---------------------------------------------------------------- */}
      {activeTab === 'catalog' ? (
        <div
          className="gym-catalog"
          data-testid="gym-catalog"
          role="tabpanel"
          aria-label={t('gymTabCatalog')}
        >
          <div className="gym-catalog__filters">
            <input
              ref={catalogSearchRef}
              type="search"
              className="b-field b-field--page b-field--capsule"
              data-testid="gym-catalog-search"
              placeholder={t('gymCatalogSearch')}
              value={catalogSearch}
              onChange={(e) => {
                setCatalogSearch(e.target.value);
                setCatalogLimit(50);
              }}
            />

            <div
              className="suite-toolbar gym-catalog__chips"
              role="group"
              aria-label={t('gymCatalogMuscles')}
              data-testid="gym-catalog-muscles"
            >
              {allCatalogMuscles.map(({ id: muscle, label }) => {
                const active = catalogMuscles.includes(muscle);
                return (
                  <button
                    key={muscle}
                    type="button"
                    className={`b-chip b-chip--interactive ${active ? 'b-chip--active' : ''}`.trim()}
                    data-testid={`gym-catalog-muscle-${slugify(muscle)}`}
                    aria-pressed={active}
                    onClick={() => {
                      setCatalogMuscles((prev) =>
                        prev.includes(muscle)
                          ? prev.filter((m) => m !== muscle)
                          : [...prev, muscle],
                      );
                      setCatalogLimit(50);
                    }}
                  >
                    {label}
                  </button>
                );
              })}
            </div>

            <div
              className="suite-toolbar gym-catalog__chips"
              role="group"
              aria-label={t('gymCatalogEquipment')}
              data-testid="gym-catalog-equipment"
            >
              {allCatalogEquipment.map(({ id: eq, label }) => {
                const active = catalogEquipment.includes(eq);
                return (
                  <button
                    key={eq}
                    type="button"
                    className={`b-chip b-chip--interactive ${active ? 'b-chip--active' : ''}`.trim()}
                    data-testid={`gym-catalog-equipment-${slugify(eq)}`}
                    aria-pressed={active}
                    onClick={() => {
                      setCatalogEquipment((prev) =>
                        prev.includes(eq) ? prev.filter((x) => x !== eq) : [...prev, eq],
                      );
                      setCatalogLimit(50);
                    }}
                  >
                    {label}
                  </button>
                );
              })}
            </div>
          </div>

          {filteredCatalog.length === 0 ? (
            <EmptyState message={t('gymCatalogEmpty')} />
          ) : (
            <>
              {filteredCatalog.slice(0, catalogLimit).map((item) => {
                const expanded = expandedCatalogId === item.id;
                return (
                  <div
                    key={item.id}
                    className="gym-catalog__row"
                    data-testid={`gym-catalog-row-${item.id}`}
                  >
                    <button
                      type="button"
                      className="gym-catalog__row-btn"
                      aria-expanded={expanded}
                      data-testid={`gym-catalog-row-btn-${item.id}`}
                      onClick={() => setExpandedCatalogId(expanded ? null : item.id)}
                    >
                      <ExerciseThumb pictures={item.pictures} media={item.media} />
                      <div className="gym-catalog__row-text">
                        <strong>{item.name}</strong>
                        <div className="settings-field-desc">
                          {[...item.primaryMuscles, item.equipment, item.level]
                            .filter(Boolean)
                            .join(' · ')}
                        </div>
                      </div>
                      {expanded ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
                    </button>

                    {expanded ? (
                      <div
                        className="gym-catalog__detail"
                        data-testid={`gym-catalog-detail-${item.id}`}
                      >
                        <ExerciseMedia
                          name={item.name}
                          pictures={item.pictures}
                          media={item.media}
                          testIdPrefix={`gym-catalog-media-${item.id}`}
                        />
                        <div className="suite-inline-row">
                          <span className="settings-field-desc">{t('gymCatalogPrimary')}:</span>
                          {item.primaryMuscles.map((m) => (
                            <Chip key={m} kind="neutral">
                              {m}
                            </Chip>
                          ))}
                          {item.secondaryMuscles.length > 0 ? (
                            <>
                              <span className="settings-field-desc">
                                {t('gymCatalogSecondary')}:
                              </span>
                              {item.secondaryMuscles.map((m) => (
                                <Chip key={m} kind="neutral">
                                  {m}
                                </Chip>
                              ))}
                            </>
                          ) : null}
                        </div>

                        {item.instructions.length > 0 ? (
                          <div>
                            <div className="suite-field-label">{t('gymCatalogSteps')}</div>
                            <ol className="gym-catalog__steps">
                              {item.instructions.map((step, i) => (
                                <li key={i}>{step}</li>
                              ))}
                            </ol>
                          </div>
                        ) : null}

                        <div>
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-testid={`gym-catalog-add-${item.id}`}
                            disabled={busy}
                            icon={<Plus size={14} />}
                            onClick={() => void handleCatalogAddToday(item)}
                          >
                            {t('gymCatalogAddToday')}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </div>
                );
              })}

              {catalogTotal > catalogLimit ? (
                <div>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid="gym-catalog-more"
                    onClick={() => setCatalogLimit((l) => l + 50)}
                  >
                    {t('gymCatalogMore')}
                  </Button>
                </div>
              ) : null}
            </>
          )}
        </div>
      ) : null}
    </div>
  );
}
