import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ExtensionQuestionDto, ExtensionQuestionFieldDto } from '../protocol';
import { isTauriRuntime } from '../transports/tauri';
import { diagLogEvent } from './desktop';
import { invokeTyped, extractNativeErrorMessage } from './internal';
import type { TauriCommandArgs, TauriCommandResult } from '../tauriCommands.generated';
import { safeUnlisten } from './runtime';

export const VIEW_WANTED_EVENT = 'brulion://view-wanted';

export const EXTENSION_TIMERS_EVENT = 'brulion://extension-timers';

export const EXTENSION_NOTIFY_EVENT = 'brulion://extension-notify';

export const EPHEMERAL_PLUGIN_APPROVAL_EVENT = 'brulion://ephemeral-plugin-approval';

export interface ExtRunningTimerDto {
  id: string;
  extensionId: string;
  timerId: string;
  extensionTitle: string;
  label: string;
  message: string;
  totalSeconds: number;
  remainingSeconds: number;
  startedAtMs: number;
  endAtMs: number;
  nativeArmed: boolean;
}

export interface ExtTimerEndedDto {
  id: string;
  extensionId: string;
  timerId: string;
  extensionTitle: string;
  label: string;
  message: string;
  seconds: number;
  endedAtMs: number;
  late: boolean;
}

export interface ExtTimersEventDto {
  timers: ExtRunningTimerDto[];
  ended?: ExtTimerEndedDto[];
}

export interface ExtNotificationEventDto {
  id: string;
  extensionId: string;
  extensionTitle: string;
  title: string;
  text: string;
  page?: string;
  pagePath?: string;
  timestampMs: number;
  deliveredOs: boolean;
}

// Wave 10 / Plugin Kernel: Live Sandboxed WASM Extensions VM, ViewTree & Exercise Catalog DTOs
export interface ExtensionCommandRefDto {
  id: string;
  label: string;
}

export interface ExtensionViewRefDto {
  id: string;
  title: string;
}

export interface PendingEphemeralApprovalDto {
  id: string;
  title: string;
  who: string;
  sha256: string;
  byteLen: number;
  sourceLang: string;
  abiVersion: number;
  permissions: string[];
  declaredCaps: string[];
  commands: ExtensionCommandRefDto[];
  views: ExtensionViewRefDto[];
  contributions: string[];
  decorators: string[];
  toolsetIds: string[];
  seamKeys: string[];
  middleware: string[];
  createdAt?: string;
}

export interface EphemeralApproveResultDto {
  ok: boolean;
  outcome: 'ok' | 'changed' | 'not_found' | 'error';
  id: string;
  sha256?: string;
  generation?: number;
  message?: string;
  error?: string;
}

export interface EphemeralExportResultDto {
  ok: boolean;
  path: string;
  sha256: string;
  requiresApproval: boolean;
  error?: string;
}

export interface BloodToolchainStatusDto {
  available: boolean;
  platform: string;
  bloodPath?: string;
  bloodVersion?: string;
  wasmLdPath?: string;
  errorCode?: string;
  error?: string;
}

export interface ExtensionRuntimeDto {
  id: string;
  name: string;
  description: string;
  builtin: boolean;
  enabled: boolean;
  permissions: string[];
  path?: string;
  commands: ExtensionCommandRefDto[];
  views: ExtensionViewRefDto[];
  errors: string[];
  /** Its reactions were stopped on this device: `writes`, `model` or `answers`. */
  reactionsStopped?: string;
  /** Loaded for this run of the app (`brulion-cli app load`): who sent it. */
  live?: string;
  /** Session-only ephemeral plugin (clears on app restart or notebook switch). */
  ephemeral?: boolean;
  /** Active generation number inside the Plugin Kernel. */
  generation?: number;
  /** Negotiated WASM ABI version (1 or 2). */
  abiVersion?: number;
  /** Source language declared by the manifest (e.g. `blood`, `rust`). */
  sourceLang?: string;
}

export interface ExtVmListDto {
  available: boolean;
  vmVersion: string;
  extensions: ExtensionRuntimeDto[];
  activeVaultPath: string | null;
  pendingEphemeral?: PendingEphemeralApprovalDto[];
}

export interface ExtTimerDto {
  extensionId: string;
  seconds: number;
  label: string;
  message: string;
}

export interface ExtStatDto {
  label: string;
  value: string;
  tone: string;
}

export interface ExtSelectOptionDto {
  label: string;
  value: unknown;
}

export type ExtMenuTargetDto =
  | { kind: 'action'; actionId: string; payload: Record<string, unknown> }
  | { kind: 'view'; viewId: string; params: Record<string, unknown> }
  | { kind: 'command'; commandId: string }
  | { kind: 'page'; page: string; line: number }
  | { kind: 'journal'; date: string };

export interface ExtMenuItemDto {
  label: string;
  icon: string;
  target: ExtMenuTargetDto;
}

export interface ExtTabItemDto {
  label: string;
  icon: string;
  viewId: string;
  params: Record<string, unknown>;
  selected: boolean;
}

export interface ExtPagerStepDto {
  label: string;
  viewId: string;
  params: Record<string, unknown>;
}

export interface ExtHeatCellDto {
  level: number;
  text: string;
}

export interface ExtHeatmapRowDto {
  label: string;
  note: string;
  cells: ExtHeatCellDto[];
}

export interface ExtChartSeriesDto {
  name: string;
  values: Array<number | null>;
}

export interface ExtMonthDayDto {
  date: string;
  day: number;
  state: string;
  actionId?: string;
  payload?: Record<string, unknown>;
  menu: ExtMenuItemDto[];
}

export interface ExtPictureDto {
  src: string;
  alt: string;
  caption: string;
  web: boolean;
  host: string;
}

export type ExtNodeDto =
  | { type: 'stack'; children: ExtNodeDto[] }
  | { type: 'card'; children: ExtNodeDto[] }
  | { type: 'row'; children: ExtNodeDto[]; bare: boolean }
  | { type: 'grid'; columns: number; children: ExtNodeDto[] }
  | { type: 'header'; title: string; text: string; button?: ExtNodeDto }
  | { type: 'tabs'; label: string; selected: string; items: ExtTabItemDto[] }
  | {
      type: 'pager';
      title: string;
      previous?: ExtPagerStepDto;
      next?: ExtPagerStepDto;
      reset?: ExtPagerStepDto;
    }
  | { type: 'heading'; text: string; level: number }
  | { type: 'text'; text: string; icon: string; tone: string; muted: boolean }
  | { type: 'markdown'; text: string; size: string; center: boolean; muted: boolean }
  | { type: 'stats'; items: ExtStatDto[] }
  | {
      type: 'button';
      label: string;
      actionId: string;
      payload: Record<string, unknown>;
      primary: boolean;
      tone: string;
      icon: string;
      hint: string;
      key: string;
    }
  | {
      type: 'openView';
      label: string;
      viewId: string;
      params: Record<string, unknown>;
      primary: boolean;
      tone: string;
      icon: string;
      styled: boolean;
    }
  | { type: 'runCommand'; label: string; commandId: string; icon: string }
  | { type: 'link'; label: string; page: string; line: number }
  | { type: 'menu'; label: string; items: ExtMenuItemDto[] }
  | {
      type: 'checkbox';
      label: string;
      checked: boolean;
      state: string;
      actionId: string;
      payload: Record<string, unknown>;
      menu: ExtMenuItemDto[];
    }
  | {
      type: 'stepper';
      value: number;
      step: number;
      unit: string;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'input';
      label: string;
      value: string;
      placeholder: string;
      submit: string;
      multiline: boolean;
      keep: boolean;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'select';
      label: string;
      selected: number;
      options: ExtSelectOptionDto[];
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'slider';
      label: string;
      value: number;
      min: number;
      max: number;
      step: number;
      unit: string;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'date';
      label: string;
      value: string;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'toggle';
      label: string;
      on: boolean;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | { type: 'progress'; label: string; value: number; max: number; tone: string }
  | { type: 'table'; columns: string[]; rows: string[][] }
  | { type: 'heatmap'; label: string; columns: string[]; rows: ExtHeatmapRowDto[]; notes: boolean }
  | { type: 'chart'; kind: string; title: string; labels: string[]; series: ExtChartSeriesDto[] }
  | { type: 'month'; month: string; label: string; days: ExtMonthDayDto[] }
  | { type: 'pictures'; label: string; items: ExtPictureDto[] }
  | { type: 'timer'; stopLabel: string }
  | { type: 'badge'; label: string; tone: string }
  | { type: 'list'; items: string[] }
  | { type: 'alert'; title: string; text: string; tone: string }
  | { type: 'divider' }
  | { type: 'empty'; title: string; text: string; icon: string }
  | { type: 'builtinSlot'; slot: string; fallback?: string };

export interface ExtViewResultDto {
  extensionId: string;
  viewId: string;
  title: string;
  generation?: number;
  root: ExtNodeDto;
  logs: string[];
  elapsedMs: number;
  timer?: ExtTimerDto;
  error?: string;
}

export type ExtSuspendedQuestionDto = ExtensionQuestionDto & {
  defaultValue?: string;
  isWasm?: boolean;
};

export interface ExtActionResultDto {
  ok: boolean;
  view: ExtViewResultDto;
  toast?: string;
  toastTone?: string;
  mutatedPaths: string[];
  openPage?: string;
  question?: ExtSuspendedQuestionDto;
  error?: string;
}

export interface ExtCommandResultDto {
  ok: boolean;
  output: string;
  value: unknown;
  logs: string[];
  toast?: string;
  toastTone?: string;
  /** The page the message's button opens. */
  openPage?: string;
  mutatedPaths: string[];
  elapsedMs: number;
  question?: ExtSuspendedQuestionDto;
  error?: string;
}

export interface ExtConsoleResultDto {
  ok: boolean;
  status: string;
  output: string;
  value: unknown;
  logs: string[];
  elapsedMs: number;
  mutatedPaths: string[];
  error?: string;
}

export interface ExerciseMuscleGroupDto {
  id: string;
  label: string;
  count: number;
}

export interface ExerciseItemDto {
  id: string;
  name: string;
  namePl: string;
  nameEn: string;
  aliases: string[];
  primaryMuscles: string[];
  primaryMuscleLabels: string[];
  secondaryMuscles: string[];
  secondaryMuscleLabels: string[];
  equipment: string;
  equipmentLabel: string;
  category: string;
  categoryLabel: string;
  level: string;
  levelLabel: string;
  instructions: string[];
  /** free-exercise-db frames (start, end) as `https://` addresses; absent when none. */
  pictures?: string[];
}

export interface ExerciseSearchResultDto {
  total: number;
  locale: string;
  muscles: ExerciseMuscleGroupDto[];
  items: ExerciseItemDto[];
}

export interface ExtVmRenderViewOptions {
  extensionId: string;
  viewId?: string;
  locale?: string;
  theme?: string;
  params?: Record<string, unknown>;
}

export interface ExtVmDispatchActionOptions {
  extensionId: string;
  viewId?: string;
  actionId: string;
  payload?: Record<string, unknown>;
  formState?: Record<string, unknown>;
}

export interface ExtVmRunCommandOptions {
  extensionId: string;
  commandId: string;
  args?: Record<string, unknown>;
  /** The name of the page on screen (`ctx.page`). */
  page?: string;
}

export interface ExtVmExercisesSearchOptions {
  query?: string;
  muscleGroup?: string;
  locale?: string;
  limit?: number;
}

export const DEFAULT_EXT_VM_LIST: ExtVmListDto = {
  available: false,
  vmVersion: '',
  extensions: [],
  activeVaultPath: null,
};

// ---------------------------------------------------------------------------
// Wave 10: Live Sandboxed Luau Extensions VM, ViewTree & Exercise Catalog
// ---------------------------------------------------------------------------

const EXT_VM_DESKTOP_ONLY_MSG =
  'Live Luau Extensions VM runs in the native Desktop or Android Tauri app.';

function normalizeExtViewResult(
  raw: Partial<TauriCommandResult<'ext_vm_render_view'>> | null | undefined,
  fallbackExtId: string,
  fallbackViewId: string,
): ExtViewResultDto {
  const root: ExtNodeDto =
    raw?.root && typeof raw.root === 'object' && typeof raw.root.type === 'string'
      ? (raw.root as ExtNodeDto)
      : { type: 'stack', children: [] };
  return {
    extensionId: typeof raw?.extensionId === 'string' ? raw.extensionId : fallbackExtId,
    viewId: typeof raw?.viewId === 'string' ? raw.viewId : fallbackViewId,
    title: typeof raw?.title === 'string' ? raw.title : fallbackExtId,
    ...(typeof raw?.generation === 'number' && Number.isFinite(raw.generation)
      ? { generation: raw.generation }
      : {}),
    root,
    logs: Array.isArray(raw?.logs) ? raw.logs.filter((l): l is string => typeof l === 'string') : [],
    elapsedMs: typeof raw?.elapsedMs === 'number' ? raw.elapsedMs : 0,
    ...(raw?.timer && typeof raw.timer === 'object' ? { timer: raw.timer } : {}),
    ...(typeof raw?.error === 'string' && raw.error.length > 0 ? { error: raw.error } : {}),
  };
}

/** The view the main window shows, as extensions hear of it (`brulion.on("route")`). */
export interface WindowRouteDto {
  view: string;
  path?: string;
  date?: string;
  extension?: string;
  name?: string;
}

/**
 * Tells the app's VM whether Restricted Mode is on and, while an extension wants to know, the
 * view on screen. Resolves with whether one does: 0, or a number that asks for the view.
 */
export async function extVmReportWindow(
  restricted: boolean,
  route: WindowRouteDto | null,
): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invokeTyped('ext_vm_report_window', {
    restricted,
    route: route
      ? {
          view: route.view,
          path: route.path ?? '',
          date: route.date ?? '',
          extension: route.extension ?? '',
          name: route.name ?? '',
        }
      : null,
  });
}

/** Hears from the app that an extension wants to know the view on screen, or no longer does. */
export function subscribeViewWanted(onAsked: (asked: number) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<number>(VIEW_WANTED_EVENT, (event) => {
    if (!disposed) onAsked(event.payload);
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent('app', 'warning', `cannot listen to ${VIEW_WANTED_EVENT}: ${String(error)}`);
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

function normalizeExtTimersEvent(
  raw: Partial<ExtTimersEventDto> | null | undefined,
): ExtTimersEventDto {
  const timers = Array.isArray(raw?.timers)
    ? raw.timers.filter(
        (item): item is ExtRunningTimerDto =>
          Boolean(item && typeof item.id === 'string' && typeof item.extensionId === 'string'),
      )
    : [];
  const ended = Array.isArray(raw?.ended)
    ? raw.ended.filter(
        (item): item is ExtTimerEndedDto =>
          Boolean(item && typeof item.id === 'string' && typeof item.extensionId === 'string'),
      )
    : [];
  return ended.length > 0 ? { timers, ended } : { timers };
}

/** Lists all persisted active extension timers from the desktop/Android VM runtime. */
export async function extVmListTimers(): Promise<ExtTimersEventDto> {
  if (!isTauriRuntime()) return { timers: [] };
  const raw = await invokeTyped('ext_vm_list_timers');
  return normalizeExtTimersEvent(raw);
}

/** Stops an active extension timer by its UI id (`ext:<extensionId>` or `ext:<extensionId>:<timerId>`). */
export async function extVmStopTimer(id: string): Promise<ExtTimersEventDto> {
  if (!isTauriRuntime()) return { timers: [] };
  const raw = await invokeTyped('ext_vm_stop_timer', { id });
  return normalizeExtTimersEvent(raw);
}

/** Subscribes to live extension timer state updates and completions (`brulion://extension-timers`). */
export function subscribeExtensionTimers(
  onUpdate: (event: ExtTimersEventDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<Partial<ExtTimersEventDto>>(EXTENSION_TIMERS_EVENT, (event) => {
    if (!disposed) onUpdate(normalizeExtTimersEvent(event.payload));
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent(
        'app',
        'warning',
        `cannot listen to ${EXTENSION_TIMERS_EVENT}: ${String(error)}`,
      );
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

/** Subscribes to genuine `brulion.notify` deliveries (`brulion://extension-notify`). */
export function subscribeExtensionNotify(
  onNotify: (event: ExtNotificationEventDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<ExtNotificationEventDto>(EXTENSION_NOTIFY_EVENT, (event) => {
    if (!disposed && event.payload && typeof event.payload.id === 'string') {
      onNotify(event.payload);
    }
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent(
        'app',
        'warning',
        `cannot listen to ${EXTENSION_NOTIFY_EVENT}: ${String(error)}`,
      );
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

function normalizeStringArray(raw: unknown): string[] {
  return Array.isArray(raw) ? raw.filter((v): v is string => typeof v === 'string') : [];
}

function normalizePendingEphemeralApproval(raw: unknown): PendingEphemeralApprovalDto | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  const id = typeof obj.id === 'string' ? obj.id.trim() : '';
  if (!id) return null;
  return {
    id,
    title: typeof obj.title === 'string' && obj.title.trim().length > 0 ? obj.title : id,
    who: typeof obj.who === 'string' ? obj.who : '',
    sha256: typeof obj.sha256 === 'string' ? obj.sha256 : '',
    byteLen: typeof obj.byteLen === 'number' && Number.isFinite(obj.byteLen) ? obj.byteLen : 0,
    sourceLang: typeof obj.sourceLang === 'string' ? obj.sourceLang : 'wasm',
    abiVersion:
      typeof obj.abiVersion === 'number' && Number.isFinite(obj.abiVersion) ? obj.abiVersion : 2,
    permissions: normalizeStringArray(obj.permissions),
    declaredCaps: normalizeStringArray(obj.declaredCaps),
    commands: Array.isArray(obj.commands)
      ? obj.commands
          .filter((c): c is ExtensionCommandRefDto => Boolean(c && typeof (c as Record<string, unknown>).id === 'string'))
          .map((c) => ({
            id: c.id,
            label: typeof c.label === 'string' && c.label.length > 0 ? c.label : c.id,
          }))
      : [],
    views: Array.isArray(obj.views)
      ? obj.views
          .filter((v): v is ExtensionViewRefDto => Boolean(v && typeof (v as Record<string, unknown>).id === 'string'))
          .map((v) => ({
            id: v.id,
            title: typeof v.title === 'string' && v.title.length > 0 ? v.title : v.id,
          }))
      : [],
    contributions: normalizeStringArray(obj.contributions),
    decorators: normalizeStringArray(obj.decorators),
    toolsetIds: normalizeStringArray(obj.toolsetIds),
    seamKeys: normalizeStringArray(obj.seamKeys),
    middleware: normalizeStringArray(obj.middleware),
    ...(typeof obj.createdAt === 'string' && obj.createdAt.length > 0
      ? { createdAt: obj.createdAt }
      : {}),
  };
}

/** Subscribes to privileged ephemeral session plugin approval requests (`brulion://ephemeral-plugin-approval`). */
export function subscribeEphemeralPluginApproval(
  onPending: (pending: PendingEphemeralApprovalDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<Partial<PendingEphemeralApprovalDto>>(EPHEMERAL_PLUGIN_APPROVAL_EVENT, (event) => {
    if (disposed) return;
    const normalized = normalizePendingEphemeralApproval(event.payload);
    if (normalized) {
      onPending(normalized);
    }
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent(
        'app',
        'warning',
        `cannot listen to ${EPHEMERAL_PLUGIN_APPROVAL_EVENT}: ${String(error)}`,
      );
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

export async function extVmList(locale?: string): Promise<ExtVmListDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_EXT_VM_LIST, extensions: [] };
  }
  try {
    const args: { locale?: string } = {};
    if (typeof locale === 'string' && locale.trim().length > 0) {
      args.locale = locale.trim();
    }
    const res = await invokeTyped('ext_vm_list', args);
    const rawList = res as (typeof res & { pendingEphemeral?: unknown[] }) | null | undefined;
    const extensions: ExtensionRuntimeDto[] = Array.isArray(rawList?.extensions)
      ? rawList.extensions
          .filter((ext) => Boolean(ext && typeof ext.id === 'string'))
          .map((ext) => {
            const extra = ext as typeof ext & {
              ephemeral?: unknown;
              generation?: unknown;
              abiVersion?: unknown;
              sourceLang?: unknown;
            };
            return {
              id: ext.id,
              name: typeof ext.name === 'string' ? ext.name : ext.id,
              description: typeof ext.description === 'string' ? ext.description : '',
              builtin: Boolean(ext.builtin),
              enabled: ext.enabled !== false,
              permissions: Array.isArray(ext.permissions)
                ? ext.permissions.filter((p): p is string => typeof p === 'string')
                : [],
              ...(typeof ext.path === 'string' && ext.path.length > 0 ? { path: ext.path } : {}),
              commands: Array.isArray(ext.commands)
                ? ext.commands
                    .filter((c): c is ExtensionCommandRefDto => Boolean(c && typeof c.id === 'string'))
                    .map((c) => ({
                      id: c.id,
                      label: typeof c.label === 'string' && c.label.length > 0 ? c.label : c.id,
                    }))
                : [],
              views: Array.isArray(ext.views)
                ? ext.views
                    .filter((v): v is ExtensionViewRefDto => Boolean(v && typeof v.id === 'string'))
                    .map((v) => ({
                      id: v.id,
                      title: typeof v.title === 'string' && v.title.length > 0 ? v.title : v.id,
                    }))
                : [],
              errors: Array.isArray(ext.errors)
                ? ext.errors.filter((e): e is string => typeof e === 'string')
                : [],
              ...(typeof ext.reactionsStopped === 'string'
                ? { reactionsStopped: ext.reactionsStopped }
                : {}),
              ...(typeof ext.live === 'string' ? { live: ext.live } : {}),
              ...(typeof extra.ephemeral === 'boolean' ? { ephemeral: extra.ephemeral } : {}),
              ...(typeof extra.generation === 'number' && Number.isFinite(extra.generation)
                ? { generation: extra.generation }
                : {}),
              ...(typeof extra.abiVersion === 'number' && Number.isFinite(extra.abiVersion)
                ? { abiVersion: extra.abiVersion }
                : {}),
              ...(typeof extra.sourceLang === 'string' && extra.sourceLang.length > 0
                ? { sourceLang: extra.sourceLang }
                : {}),
            };
          })
      : [];
    const pendingEphemeral = Array.isArray(rawList?.pendingEphemeral)
      ? rawList.pendingEphemeral
          .map(normalizePendingEphemeralApproval)
          .filter((item): item is PendingEphemeralApprovalDto => item !== null)
      : [];
    return {
      available: rawList?.available !== false,
      vmVersion: typeof rawList?.vmVersion === 'string' ? rawList.vmVersion : '',
      extensions,
      activeVaultPath: typeof rawList?.activeVaultPath === 'string' ? rawList.activeVaultPath : null,
      ...(pendingEphemeral.length > 0 ? { pendingEphemeral } : {}),
    };
  } catch {
    return { ...DEFAULT_EXT_VM_LIST, extensions: [] };
  }
}

export async function extVmRenderView(options: ExtVmRenderViewOptions): Promise<ExtViewResultDto> {
  if (!isTauriRuntime()) {
    return {
      extensionId: options.extensionId,
      viewId: options.viewId ?? '',
      title: options.extensionId,
      root: { type: 'empty', title: options.extensionId, text: EXT_VM_DESKTOP_ONLY_MSG, icon: '' },
      logs: [],
      elapsedMs: 0,
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: TauriCommandArgs<'ext_vm_render_view'> = { extensionId: options.extensionId };
    if (options.viewId) args.viewId = options.viewId;
    if (options.locale) args.locale = options.locale;
    if (options.theme) args.theme = options.theme;
    if (options.params) args.params = options.params;
    const res = await invokeTyped('ext_vm_render_view', args);
    return normalizeExtViewResult(res, options.extensionId, options.viewId ?? '');
  } catch (err) {
    const message = extractNativeErrorMessage(err);
    return {
      extensionId: options.extensionId,
      viewId: options.viewId ?? '',
      title: options.extensionId,
      root: { type: 'alert', title: options.extensionId, text: message, tone: 'danger' },
      logs: [],
      elapsedMs: 0,
      error: message,
    };
  }
}

function normalizeExtQuestionField(raw: unknown): ExtensionQuestionFieldDto | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  const key = typeof obj.key === 'string' ? obj.key : '';
  if (!key) return null;
  const kind = typeof obj.kind === 'string' && obj.kind ? obj.kind : 'text';
  const rawValue = typeof obj.value === 'string' ? obj.value : '';
  const textValue = typeof obj.textValue === 'string' ? obj.textValue : rawValue;
  const parsedNum =
    typeof obj.numberValue === 'number' && Number.isFinite(obj.numberValue)
      ? obj.numberValue
      : rawValue.trim().length > 0 && Number.isFinite(Number(rawValue))
        ? Number(rawValue)
        : typeof obj.min === 'number' && Number.isFinite(obj.min)
          ? obj.min
          : 0;
  return {
    key,
    kind,
    label: typeof obj.label === 'string' && obj.label ? obj.label : key,
    placeholder: typeof obj.placeholder === 'string' ? obj.placeholder : '',
    textValue,
    numberValue: parsedNum,
    step: typeof obj.step === 'number' && Number.isFinite(obj.step) ? obj.step : 1,
    unit: typeof obj.unit === 'string' ? obj.unit : '',
    ...(typeof obj.min === 'number' && Number.isFinite(obj.min) ? { min: obj.min } : {}),
    ...(typeof obj.max === 'number' && Number.isFinite(obj.max) ? { max: obj.max } : {}),
  };
}

function normalizeExtSuspendedQuestion(raw: unknown): ExtSuspendedQuestionDto | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const obj = raw as Record<string, unknown>;
  if (typeof obj.serial !== 'number' || !Number.isFinite(obj.serial)) return undefined;
  const kind = typeof obj.kind === 'string' && obj.kind ? obj.kind : 'ask';
  const extensionId = typeof obj.extensionId === 'string' ? obj.extensionId : '';
  const extensionTitle =
    typeof obj.extensionTitle === 'string' && obj.extensionTitle ? obj.extensionTitle : extensionId;
  const title = typeof obj.title === 'string' ? obj.title : '';
  const fields = Array.isArray(obj.fields)
    ? obj.fields
        .map(normalizeExtQuestionField)
        .filter((f): f is ExtensionQuestionFieldDto => f !== null)
    : [];
  const options = Array.isArray(obj.options)
    ? obj.options.filter((o): o is string => typeof o === 'string')
    : [];
  return {
    serial: obj.serial,
    kind,
    extensionId,
    extensionTitle,
    title,
    details: typeof obj.details === 'string' ? obj.details : '',
    placeholder: typeof obj.placeholder === 'string' ? obj.placeholder : '',
    options,
    fields,
    ...(typeof obj.defaultValue === 'string' && obj.defaultValue.length > 0
      ? { defaultValue: obj.defaultValue }
      : {}),
    ...(typeof obj.isWasm === 'boolean' ? { isWasm: obj.isWasm } : {}),
  };
}

export async function extVmDispatchAction(
  options: ExtVmDispatchActionOptions,
): Promise<ExtActionResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      view: normalizeExtViewResult(undefined, options.extensionId, options.viewId ?? ''),
      mutatedPaths: [],
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: TauriCommandArgs<'ext_vm_dispatch_action'> = {
      extensionId: options.extensionId,
      actionId: options.actionId,
    };
    if (options.viewId) args.viewId = options.viewId;
    if (options.payload) args.payload = options.payload;
    if (options.formState) args.formState = options.formState;
    const res = await invokeTyped('ext_vm_dispatch_action', args);
    const question = normalizeExtSuspendedQuestion(res?.question);
    return {
      ok: Boolean(res?.ok),
      view: normalizeExtViewResult(res?.view, options.extensionId, options.viewId ?? ''),
      ...(typeof res?.toast === 'string' && res.toast.length > 0 ? { toast: res.toast } : {}),
      ...(typeof res?.toastTone === 'string' && res.toastTone.length > 0
        ? { toastTone: res.toastTone }
        : {}),
      mutatedPaths: Array.isArray(res?.mutatedPaths)
        ? res.mutatedPaths.filter((p): p is string => typeof p === 'string')
        : [],
      ...(typeof res?.openPage === 'string' && res.openPage.length > 0
        ? { openPage: res.openPage }
        : {}),
      ...(question ? { question } : {}),
      ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    const message = extractNativeErrorMessage(err);
    return {
      ok: false,
      view: normalizeExtViewResult(undefined, options.extensionId, options.viewId ?? ''),
      mutatedPaths: [],
      error: message,
    };
  }
}

function failedExtCommand(error: string): ExtCommandResultDto {
  return {
    ok: false,
    output: '',
    value: null,
    logs: [],
    mutatedPaths: [],
    elapsedMs: 0,
    error,
  };
}

function normalizeExtCommandResult(
  res: Partial<TauriCommandResult<'ext_vm_run_command'>> | null | undefined,
): ExtCommandResultDto {
  const question = normalizeExtSuspendedQuestion(res?.question);
  const text = (value: unknown) => (typeof value === 'string' && value.length > 0 ? value : null);
  const toast = text(res?.toast);
  const toastTone = text(res?.toastTone);
  const openPage = text(res?.openPage);
  const error = text(res?.error);
  return {
    ok: Boolean(res?.ok),
    output: typeof res?.output === 'string' ? res.output : '',
    value: res?.value ?? null,
    logs: Array.isArray(res?.logs) ? res.logs.filter((l): l is string => typeof l === 'string') : [],
    ...(toast ? { toast } : {}),
    ...(toastTone ? { toastTone } : {}),
    ...(openPage ? { openPage } : {}),
    mutatedPaths: Array.isArray(res?.mutatedPaths)
      ? res.mutatedPaths.filter((p): p is string => typeof p === 'string')
      : [],
    elapsedMs: typeof res?.elapsedMs === 'number' ? res.elapsedMs : 0,
    ...(question ? { question } : {}),
    ...(error ? { error } : {}),
  };
}

export async function extVmRunCommand(
  options: ExtVmRunCommandOptions,
): Promise<ExtCommandResultDto> {
  if (!isTauriRuntime()) return failedExtCommand(EXT_VM_DESKTOP_ONLY_MSG);
  try {
    const args: TauriCommandArgs<'ext_vm_run_command'> = {
      extensionId: options.extensionId,
      commandId: options.commandId,
    };
    if (options.args) args.args = options.args;
    if (options.page) args.page = options.page;
    return normalizeExtCommandResult(
      await invokeTyped('ext_vm_run_command', args),
    );
  } catch (err) {
    return failedExtCommand(extractNativeErrorMessage(err));
  }
}

/**
 * Takes an extension loaded for this run of the app (`brulion-cli app load`) out again, by the id
 * of its row in `extVmList`. `false`: there was none.
 */
export async function extVmUnloadLive(id: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return (await invokeTyped('ext_vm_unload_live', { id })) === true;
  } catch (err) {
    throw new Error(extractNativeErrorMessage(err));
  }
}

/**
 * Approves a staged privileged ephemeral session plugin by id and SHA-256 (WebView-only gate).
 * Returns `outcome: 'changed'` if the staged bytes were superseded since review began.
 */
export async function extVmApproveEphemeral(
  id: string,
  expectedSha256: string,
): Promise<EphemeralApproveResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      outcome: 'error',
      id,
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const res = await invokeTyped('ext_vm_approve_ephemeral', { id, expectedSha256 });
    const rawOutcome = typeof res?.outcome === 'string' ? res.outcome : res?.ok ? 'ok' : 'error';
    const outcome: EphemeralApproveResultDto['outcome'] =
      rawOutcome === 'ok' || rawOutcome === 'changed' || rawOutcome === 'not_found'
        ? rawOutcome
        : 'error';
    return {
      ok: Boolean(res?.ok),
      outcome,
      id: typeof res?.id === 'string' ? res.id : id,
      ...(typeof res?.sha256 === 'string' && res.sha256.length > 0 ? { sha256: res.sha256 } : {}),
      ...(typeof res?.generation === 'number' && Number.isFinite(res.generation)
        ? { generation: res.generation }
        : {}),
      ...(typeof res?.message === 'string' && res.message.length > 0
        ? { message: res.message }
        : {}),
      ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    return {
      ok: false,
      outcome: 'error',
      id,
      error: extractNativeErrorMessage(err),
    };
  }
}

/** Discards a staged pending ephemeral session plugin without activating it. */
export async function extVmRejectEphemeral(id: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return (await invokeTyped('ext_vm_reject_ephemeral', { id })) === true;
  } catch (err) {
    throw new Error(extractNativeErrorMessage(err));
  }
}

/**
 * Promotes an active ephemeral session WASM plugin into a durable vault note under `Plugins/`
 * (`Wtyczki/` / `Erweiterungen/`). Never auto-approves the note in `ext-approvals.json`.
 */
export async function extVmExportEphemeral(
  id: string,
  outPath?: string,
): Promise<EphemeralExportResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      path: '',
      sha256: '',
      requiresApproval: true,
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: TauriCommandArgs<'ext_vm_export_ephemeral'> = { id };
    if (typeof outPath === 'string' && outPath.trim().length > 0) {
      args.outPath = outPath.trim();
    }
    const res = await invokeTyped('ext_vm_export_ephemeral', args);
    return {
      ok: Boolean(res?.ok),
      path: typeof res?.path === 'string' ? res.path : '',
      sha256: typeof res?.sha256 === 'string' ? res.sha256 : '',
      requiresApproval: res?.requiresApproval !== false,
      ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    return {
      ok: false,
      path: '',
      sha256: '',
      requiresApproval: true,
      error: extractNativeErrorMessage(err),
    };
  }
}

/** Probes availability of the external desktop Blood toolchain for Blood Scratch / REPL. */
export async function extVmBloodStatus(): Promise<BloodToolchainStatusDto> {
  if (!isTauriRuntime()) {
    return {
      available: false,
      platform: 'web',
      errorCode: 'blood_toolchain_unavailable',
      error: 'Blood Scratch / REPL requires the desktop app with an external Blood toolchain.',
    };
  }
  try {
    const res = await invokeTyped('ext_vm_blood_status');
    if (!res || typeof res !== 'object') {
      return {
        available: false,
        platform: 'desktop',
        errorCode: 'blood_toolchain_unavailable',
      };
    }
    return {
      available: Boolean(res.available),
      platform: typeof res.platform === 'string' && res.platform.length > 0 ? res.platform : 'desktop',
      ...(typeof res.bloodPath === 'string' && res.bloodPath.length > 0
        ? { bloodPath: res.bloodPath }
        : {}),
      ...(typeof res.bloodVersion === 'string' && res.bloodVersion.length > 0
        ? { bloodVersion: res.bloodVersion }
        : {}),
      ...(typeof res.wasmLdPath === 'string' && res.wasmLdPath.length > 0
        ? { wasmLdPath: res.wasmLdPath }
        : {}),
      ...(typeof res.errorCode === 'string' && res.errorCode.length > 0
        ? { errorCode: res.errorCode }
        : {}),
      ...(typeof res.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    return {
      available: false,
      platform: 'desktop',
      errorCode: 'blood_toolchain_unavailable',
      error: extractNativeErrorMessage(err),
    };
  }
}

/** Clears accumulated Blood Scratch / REPL session definitions and removes its cache dir. */
export async function extVmBloodScratchReset(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return (await invokeTyped('ext_vm_blood_scratch_reset')) === true;
  } catch (err) {
    throw new Error(extractNativeErrorMessage(err));
  }
}

export async function extVmEvalConsole(
  code: string,
  extensionId?: string,
  allowWrite?: boolean,
): Promise<ExtConsoleResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      status: 'unavailable',
      output: '',
      value: null,
      logs: [],
      elapsedMs: 0,
      mutatedPaths: [],
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: TauriCommandArgs<'ext_vm_eval_console'> = { code };
    if (typeof extensionId === 'string' && extensionId.trim().length > 0) {
      args.extensionId = extensionId.trim();
    }
    if (typeof allowWrite === 'boolean') {
      args.allowWrite = allowWrite;
    }
    const res = await invokeTyped('ext_vm_eval_console', args);
    return {
      ok: Boolean(res?.ok),
      status: typeof res?.status === 'string' ? res.status : res?.ok ? 'ok' : 'error',
      output: typeof res?.output === 'string' ? res.output : '',
      value: res?.value ?? null,
      logs: Array.isArray(res?.logs) ? res.logs.filter((l): l is string => typeof l === 'string') : [],
      elapsedMs: typeof res?.elapsedMs === 'number' ? res.elapsedMs : 0,
      mutatedPaths: Array.isArray(res?.mutatedPaths)
        ? res.mutatedPaths.filter((p): p is string => typeof p === 'string')
        : [],
      ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    return {
      ok: false,
      status: 'error',
      output: '',
      value: null,
      logs: [],
      elapsedMs: 0,
      mutatedPaths: [],
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function extVmExercisesSearch(
  options?: ExtVmExercisesSearchOptions,
): Promise<ExerciseSearchResultDto> {
  const fallbackLocale = options?.locale ?? 'pl';
  if (!isTauriRuntime()) {
    return { total: 0, locale: fallbackLocale, muscles: [], items: [] };
  }
  try {
    const args: Record<string, unknown> = {};
    if (typeof options?.query === 'string' && options.query.trim().length > 0) {
      args.query = options.query.trim();
    }
    if (typeof options?.muscleGroup === 'string' && options.muscleGroup.trim().length > 0) {
      args.muscleGroup = options.muscleGroup.trim();
    }
    if (typeof options?.locale === 'string' && options.locale.trim().length > 0) {
      args.locale = options.locale.trim();
    }
    if (typeof options?.limit === 'number' && options.limit > 0) {
      args.limit = Math.floor(options.limit);
    }
    const res = await invokeTyped('ext_vm_exercises_search', args);
    return {
      total: typeof res?.total === 'number' ? res.total : 0,
      locale: typeof res?.locale === 'string' ? res.locale : fallbackLocale,
      muscles: Array.isArray(res?.muscles) ? res.muscles : [],
      items: Array.isArray(res?.items) ? res.items : [],
    };
  } catch {
    return { total: 0, locale: fallbackLocale, muscles: [], items: [] };
  }
}

export interface ExtMacroEvalResultDto {
  ok: boolean;
  text: string;
  state: 'ok' | 'off' | 'error' | 'unknown';
  error?: string;
}

export async function extVmEvalMacro(
  extensionId: string,
  macroName: string,
  args?: string,
  pagePath?: string,
): Promise<ExtMacroEvalResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, text: '', state: 'unknown', error: 'Native VM unavailable' };
  }
  const raw = await invokeTyped('ext_vm_eval_macro', {
    extensionId,
    macroName,
    arguments: args ?? '',
    pagePath,
  });
  if (!raw) return { ok: false, text: '', state: 'unknown' };
  const state: ExtMacroEvalResultDto['state'] =
    raw.state === 'ok' || raw.state === 'off' || raw.state === 'error' ? raw.state : 'unknown';
  return { ...raw, state };
}

export async function extVmAnswerQuestion(payload: {
  callId: number;
  isWasm?: boolean;
  cancelled?: boolean;
  answer?: unknown;
}): Promise<ExtCommandResultDto> {
  if (!isTauriRuntime()) return failedExtCommand('Native VM unavailable');
  try {
    return normalizeExtCommandResult(
      await invokeTyped('ext_vm_answer_question', payload),
    );
  } catch (err) {
    return failedExtCommand(extractNativeErrorMessage(err));
  }
}
