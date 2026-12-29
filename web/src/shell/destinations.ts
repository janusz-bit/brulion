import type { TranslationKey } from '@/i18n';
import type {
  DestinationKind,
  ExtensionAppOverlayDto,
  ExtensionDestinationDto,
  ExtensionPaletteCommandDto,
  ExtensionSummary,
  PlatformKind,
  UiLayoutSnapshot,
} from '@/rpc';

/**
 * Single source of truth for canonical built-in extension IDs, navigation destinations,
 * extension-ownership gating, rail ordering, and dynamic plugin screens across desktop, tablet,
 * mobile, and browser WASM.
 */

export type DestinationGroup = 'primary' | 'productivity' | 'library' | 'workspace' | 'plugin';

export type BuiltinNavDestinationId =
  | 'journal'
  | 'calendar'
  | 'tasks'
  | 'habits'
  | 'flashcards'
  | 'gym'
  | 'canvas'
  | 'bases'
  | 'allPages'
  | 'tags'
  | 'graph'
  | 'attachments'
  | 'search'
  | 'agents'
  | 'extensions'
  | 'settings';

export interface DestinationSpec {
  id: BuiltinNavDestinationId;
  /** Layout ID used in `UiLayoutSnapshot` (e.g. `journals` maps to `journal`). */
  layoutId: string;
  labelKey: TranslationKey;
  /** Icon name understood by `<BrulionIcon>` (or `'database'` for Lucide Database). */
  icon: string;
  group: DestinationGroup;
  /** Built-in extension ID required for this destination to be visible & reachable. */
  requiresExtension?: 'nawyki' | 'fiszki' | 'silownia' | 'asystent';
  /** When true, `requiresExtension` only gates on Browser WASM (e.g. `agents` vs desktop Code Mode). */
  gateOnWebOnly?: boolean;
  /**
   * True when the view already renders a primary coral CTA in its main workspace, so the right
   * Inspector must demote its own "+ Task" action to `secondary` (One Warm Light Rule).
   */
  ownsPrimaryAction?: boolean;
  /** Surfaces where this destination participates. */
  surfaces: {
    rail?: boolean;
    mobilePill?: boolean;
    mobileDrawer?: boolean;
    agentsSwitcher?: boolean;
    bottomNavCandidate?: boolean;
  };
  /** Default mobile drawer card group (0, 1, 2). */
  mobileDrawerGroup?: 0 | 1 | 2;
}

/**
 * Ordered catalog of built-in navigation destinations. Every navigation surface (`Rail`,
 * `MobileChrome` pill & drawer, `Agents ▾` switcher, `SettingsLayoutSection`, `Inspector`) derives
 * its visible entries from this catalog rather than duplicating hardcoded arrays.
 */
export const BUILTIN_DESTINATIONS: readonly DestinationSpec[] = [
  {
    id: 'journal',
    layoutId: 'journals',
    labelKey: 'navJournal',
    icon: 'book-open',
    group: 'primary',
    ownsPrimaryAction: false,
    surfaces: { rail: true, mobilePill: true, agentsSwitcher: true, bottomNavCandidate: true },
  },
  {
    id: 'calendar',
    layoutId: 'calendar',
    labelKey: 'navCalendar',
    icon: 'calendar',
    group: 'primary',
    ownsPrimaryAction: false,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 0,
  },
  {
    id: 'tasks',
    layoutId: 'tasks',
    labelKey: 'navTasks',
    icon: 'list-todo',
    group: 'primary',
    ownsPrimaryAction: true,
    surfaces: { rail: true, mobilePill: true, agentsSwitcher: true, bottomNavCandidate: true },
  },
  {
    id: 'habits',
    layoutId: 'habits',
    labelKey: 'navHabits',
    icon: 'flame',
    group: 'productivity',
    requiresExtension: 'nawyki',
    ownsPrimaryAction: true,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 0,
  },
  {
    id: 'flashcards',
    layoutId: 'flashcards',
    labelKey: 'navFlashcards',
    icon: 'layers',
    group: 'productivity',
    requiresExtension: 'fiszki',
    ownsPrimaryAction: true,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 0,
  },
  {
    id: 'gym',
    layoutId: 'gym',
    labelKey: 'navGym',
    icon: 'dumbbell',
    group: 'productivity',
    requiresExtension: 'silownia',
    ownsPrimaryAction: true,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 0,
  },
  {
    id: 'canvas',
    layoutId: 'canvas',
    labelKey: 'navCanvas',
    icon: 'layout-grid',
    group: 'productivity',
    ownsPrimaryAction: true,
    surfaces: { rail: true, mobileDrawer: true, agentsSwitcher: true },
    mobileDrawerGroup: 1,
  },
  {
    id: 'bases',
    layoutId: 'bases',
    labelKey: 'navBases',
    icon: 'database',
    group: 'productivity',
    ownsPrimaryAction: true,
    surfaces: { rail: true, mobileDrawer: true, agentsSwitcher: true },
    mobileDrawerGroup: 1,
  },
  {
    id: 'allPages',
    layoutId: 'allPages',
    labelKey: 'navAllPages',
    icon: 'files',
    group: 'library',
    ownsPrimaryAction: true,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 1,
  },
  {
    id: 'tags',
    layoutId: 'tags',
    labelKey: 'navTags',
    icon: 'hash',
    group: 'library',
    ownsPrimaryAction: false,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 1,
  },
  {
    id: 'graph',
    layoutId: 'graph',
    labelKey: 'navGraph',
    icon: 'network',
    group: 'library',
    ownsPrimaryAction: false,
    surfaces: {
      rail: true,
      mobilePill: true,
      mobileDrawer: true,
      agentsSwitcher: true,
      bottomNavCandidate: true,
    },
    mobileDrawerGroup: 1,
  },
  {
    id: 'attachments',
    layoutId: 'attachments',
    labelKey: 'navAttachments',
    icon: 'paperclip',
    group: 'library',
    ownsPrimaryAction: false,
    surfaces: { rail: true, mobileDrawer: true, agentsSwitcher: true },
    mobileDrawerGroup: 2,
  },
  {
    id: 'search',
    layoutId: 'search',
    labelKey: 'navSearch',
    icon: 'search',
    group: 'library',
    ownsPrimaryAction: false,
    surfaces: { rail: true, mobilePill: true, agentsSwitcher: true, bottomNavCandidate: true },
  },
  {
    id: 'agents',
    layoutId: 'agents',
    labelKey: 'navAgents',
    icon: 'sparkles',
    group: 'workspace',
    requiresExtension: 'asystent',
    gateOnWebOnly: true,
    ownsPrimaryAction: false,
    surfaces: { rail: true, mobilePill: true },
  },
  {
    id: 'extensions',
    layoutId: 'extensions',
    labelKey: 'navExtensions',
    icon: 'puzzle',
    group: 'workspace',
    ownsPrimaryAction: true,
    surfaces: { rail: true, mobileDrawer: true, agentsSwitcher: true },
    mobileDrawerGroup: 2,
  },
  {
    id: 'settings',
    layoutId: 'settings',
    labelKey: 'navSettings',
    icon: 'settings',
    group: 'workspace',
    ownsPrimaryAction: false,
    surfaces: { agentsSwitcher: true },
  },
];

const SPEC_BY_ID = new Map<DestinationKind, DestinationSpec>(
  BUILTIN_DESTINATIONS.map((spec) => [spec.id, spec]),
);

const SPEC_BY_LAYOUT_ID = new Map<string, DestinationSpec>(
  BUILTIN_DESTINATIONS.flatMap((spec) => [
    [spec.id, spec] as const,
    [spec.layoutId, spec] as const,
  ]),
);

/** Normalize legacy/mock extension IDs to their canonical Rust ID. */
export function canonicalExtensionId(raw: string): string {
  switch (raw.trim()) {
    case 'ext-gym':
    case 'gym':
    case 'silownia':
    case 'siłownia':
      return 'silownia';
    case 'ext-habits':
    case 'habits':
    case 'nawyki':
      return 'nawyki';
    case 'ext-flashcards':
    case 'flashcards':
    case 'fiszki':
      return 'fiszki';
    case 'ext-assistant':
    case 'assistant':
    case 'asystent':
      return 'asystent';
    default:
      return raw.trim();
  }
}

/** Check whether an extension ID is currently enabled in `extensions`. Built-ins default to `true` before load. */
export function isExtensionEnabled(
  extensions: readonly ExtensionSummary[],
  rawId: string,
): boolean {
  const cid = canonicalExtensionId(rawId);
  const found = extensions.find((ext) => canonicalExtensionId(ext.id) === cid);
  if (found) return found.enabled;
  return cid === 'silownia' || cid === 'nawyki' || cid === 'fiszki' || cid === 'asystent';
}

/** Return the required built-in extension ID for `destination` on `platform`, or `null` if core. */
export function requiredExtensionForDestination(
  destination: DestinationKind,
  platform: PlatformKind,
): string | null {
  const spec = SPEC_BY_ID.get(destination);
  if (!spec?.requiresExtension) return null;
  if (spec.gateOnWebOnly && platform !== 'web') return null;
  return spec.requiresExtension;
}

/** Whether `destination` is currently enabled and allowed to appear in navigation menus. */
export function isDestinationEnabled(
  destination: DestinationKind,
  extensions: readonly ExtensionSummary[],
  platform: PlatformKind,
): boolean {
  const req = requiredExtensionForDestination(destination, platform);
  if (!req) return true;
  return isExtensionEnabled(extensions, req);
}

/** Whether a destination view renders its own primary coral CTA (One Warm Light Rule for Inspector). */
export function destinationOwnsPrimaryAction(destination: DestinationKind): boolean {
  return SPEC_BY_ID.get(destination)?.ownsPrimaryAction ?? false;
}

/** Map a `UiLayoutSnapshot` item ID (`journals`, `habits`, ...) back to its `DestinationSpec`. */
export function destinationForLayoutId(layoutId: string): DestinationSpec | undefined {
  return SPEC_BY_LAYOUT_ID.get(layoutId);
}

/**
 * Resolve the ordered, visibility-filtered groups for the Desktop/Tablet Rail.
 *
 * Honors:
 * 1. Extension enabled state (`extensions[].enabled`) — disabled extensions disappear completely.
 * 2. User visibility (`uiLayout.railItems[].visible`).
 * 3. User custom order (`uiLayout.railItems` ordering within and across groups).
 */
export function getVisibleRailGroups(options: {
  extensions: readonly ExtensionSummary[];
  uiLayout: UiLayoutSnapshot | null;
  platform: PlatformKind;
}): DestinationSpec[][] {
  const { extensions, uiLayout, platform } = options;

  const hiddenIds = new Set<string>();
  const customOrder = new Map<string, number>();
  const separatorAfterIds = new Set<string>();
  if (uiLayout?.railItems) {
    uiLayout.railItems.forEach((item, index) => {
      const spec = destinationForLayoutId(item.id);
      if (!spec) return;
      customOrder.set(spec.id, index);
      if (!item.visible) {
        hiddenIds.add(spec.id);
      }
      if (item.separatorAfter) {
        separatorAfterIds.add(spec.id);
      }
    });
  }

  const eligible = BUILTIN_DESTINATIONS.filter(
    (spec) =>
      spec.surfaces.rail &&
      !hiddenIds.has(spec.id) &&
      isDestinationEnabled(spec.id, extensions, platform),
  );

  const groups: DestinationGroup[] = ['primary', 'productivity', 'library', 'workspace'];
  const groupRank = (g: DestinationGroup): number => groups.indexOf(g);

  // Explicit separators (`|`) in the layout DSL take full ownership of group boundaries.
  if (separatorAfterIds.size > 0 && customOrder.size > 0) {
    const listed = eligible
      .filter((spec) => customOrder.has(spec.id))
      .sort((a, b) => (customOrder.get(a.id) ?? 0) - (customOrder.get(b.id) ?? 0));
    const unlisted = eligible.filter((spec) => !customOrder.has(spec.id));
    const result: DestinationSpec[][] = [];
    let current: DestinationSpec[] = [];
    for (const spec of listed) {
      current.push(spec);
      if (separatorAfterIds.has(spec.id)) {
        result.push(current);
        current = [];
      }
    }
    if (current.length > 0) result.push(current);
    for (const g of groups) {
      const extra = unlisted.filter((spec) => spec.group === g);
      if (extra.length > 0) result.push(extra);
    }
    return result;
  }

  // Detect whether the user explicitly moved an item across group boundaries (e.g. Search before Journal).
  const listedEligible = eligible
    .filter((spec) => customOrder.has(spec.id))
    .sort((a, b) => (customOrder.get(a.id) ?? 0) - (customOrder.get(b.id) ?? 0));
  const hasCrossGroupReorder = listedEligible.some((spec, idx) => {
    if (idx === 0) return false;
    const prev = listedEligible[idx - 1];
    return prev !== undefined && groupRank(spec.group) < groupRank(prev.group);
  });

  if (hasCrossGroupReorder) {
    const unlisted = eligible.filter((spec) => !customOrder.has(spec.id));
    const ordered = [...listedEligible, ...unlisted];
    const result: DestinationSpec[][] = [];
    let current: DestinationSpec[] = [];
    for (const spec of ordered) {
      if (current.length > 0 && current[current.length - 1]?.group !== spec.group) {
        result.push(current);
        current = [];
      }
      current.push(spec);
    }
    if (current.length > 0) result.push(current);
    return result;
  }

  // Preserve canonical 4 rail groups (3 dividers) while honoring custom item ordering within each group.
  return groups
    .map((g) => {
      const items = eligible.filter((spec) => spec.group === g);
      if (customOrder.size === 0) return items;
      return [...items].sort((a, b) => {
        const oa = customOrder.get(a.id);
        const ob = customOrder.get(b.id);
        if (oa !== undefined && ob !== undefined) return oa - ob;
        return BUILTIN_DESTINATIONS.indexOf(a) - BUILTIN_DESTINATIONS.indexOf(b);
      });
    })
    .filter((items) => items.length > 0);
}

/** Resolve enabled `Agents ▾` switcher destinations. */
export function getAgentsSwitcherDestinations(options: {
  extensions: readonly ExtensionSummary[];
  platform: PlatformKind;
}): DestinationSpec[] {
  return BUILTIN_DESTINATIONS.filter(
    (spec) =>
      spec.surfaces.agentsSwitcher &&
      isDestinationEnabled(spec.id, options.extensions, options.platform),
  );
}

/** Resolve enabled Settings → Layout bottom-nav candidate IDs. */
export function getBottomNavCandidateIds(options: {
  extensions: readonly ExtensionSummary[];
  platform: PlatformKind;
}): string[] {
  return BUILTIN_DESTINATIONS.filter(
    (spec) =>
      spec.surfaces.bottomNavCandidate &&
      isDestinationEnabled(spec.id, options.extensions, options.platform),
  ).map((spec) => spec.layoutId);
}

/**
 * Whether the extension `rawId` may run as far as the window knows: it was loaded for this run of
 * the app (`brulion-cli app load`), or it is switched on.
 */
export function isExtensionRunnable(
  extensions: readonly ExtensionSummary[],
  overlay: ExtensionAppOverlayDto | null,
  rawId: string,
): boolean {
  return Boolean(overlay?.live?.includes(rawId)) || isExtensionEnabled(extensions, rawId);
}

/** `isExtensionRunnable`, and the version on disk is the one approved on this device. */
function mayOfferExtension(
  extensions: readonly ExtensionSummary[],
  overlay: ExtensionAppOverlayDto | null,
  id: string,
): boolean {
  if (overlay?.live?.includes(id)) return true;
  if (!isExtensionEnabled(extensions, id)) return false;
  return extensions.find((ext) => ext.id === id)?.trusted !== false;
}

/**
 * The commands the palette offers of extensions: the built-ins', then the notebook's own that may
 * run (switched on, approved in the version on disk, or loaded for this run). Restricted mode
 * leaves only the built-ins'.
 */
export function getExtensionCommands(options: {
  overlay: ExtensionAppOverlayDto | null;
  extensions: readonly ExtensionSummary[];
  restrictedMode: boolean;
}): ExtensionPaletteCommandDto[] {
  const { overlay, extensions, restrictedMode } = options;
  const builtIn = extensions
    .filter((ext) => ext.builtIn && ext.enabled)
    // (In a replaced built-in's place runs the notebook's code, or code loaded for this run.)
    .filter((ext) => !restrictedMode || !overlay?.replaced.includes(ext.id))
    .flatMap((ext) =>
      ext.commands.map((cmd) => ({
        extension: ext.id,
        extensionTitle: ext.name,
        commandId: cmd.id,
        label: cmd.title,
      })),
    );
  if (restrictedMode) return builtIn;
  return [
    ...builtIn,
    ...(overlay?.commands ?? []).filter((cmd) =>
      mayOfferExtension(extensions, overlay, cmd.extension),
    ),
  ];
}

/**
 * The extensions only the app's VM can run (`src-tauri/src/extensions_vm.rs`): the Luau of pages
 * and files of the notebook, built-ins with an edited source, and plugins that react to events
 * (`brulion.on`), that are switched on and approved. '' without any: then nobody needs the VM to
 * be told about.
 */
export function luauExtensionsKey(extensions: readonly ExtensionSummary[]): string {
  return extensions
    .filter(
      (ext) =>
        ext.enabled &&
        ext.trusted &&
        (ext.id.startsWith('page:') ||
          ext.id.startsWith('file:') ||
          (ext.builtIn && ext.customized === true) ||
          (ext.reactions?.length ?? 0) > 0),
    )
    .map((ext) => ext.id)
    .join('\n');
}

/** Whether the extension's code is Luau of the notebook, which the browser edition cannot run. */
export function isLuauOfNotebook(extensionId: string): boolean {
  return extensionId.startsWith('page:') || extensionId.startsWith('file:');
}

/** Resolve dynamic screens contributed by enabled & approved user extensions. */
export function getPluginDestinations(options: {
  overlay: ExtensionAppOverlayDto | null;
  extensions: readonly ExtensionSummary[];
  restrictedMode: boolean;
}): ExtensionDestinationDto[] {
  if (options.restrictedMode || !options.overlay) return [];
  const { overlay, extensions } = options;
  return overlay.destinations.filter((dest) =>
    mayOfferExtension(extensions, overlay, dest.extension),
  );
}

/**
 * Protected built-in views that extensions are NEVER allowed to replace via `brulion.app.replaceView`
 * so a faulty or malicious plugin can never lock the user out of Settings or Extensions.
 */
const PROTECTED_BUILTIN_VIEWS = new Set<string>(['settings', 'extensions']);

/**
 * Normalize a `replaceView` target name (e.g. `"journals"` from `docs/EXTENSIONS.md` → `"journal"`)
 * to its `DestinationKind`.
 */
export function normalizeReplaceableBuiltin(builtin: string): string {
  const match = BUILTIN_DESTINATIONS.find((spec) => spec.layoutId === builtin);
  return match ? match.id : builtin;
}

/** Find an active `replaceView` override for `destination`, if allowed (not in Restricted Mode). */
export function findViewReplacement(options: {
  destination: DestinationKind;
  overlay: ExtensionAppOverlayDto | null;
  extensions: readonly ExtensionSummary[];
  restrictedMode: boolean;
}) {
  if (options.restrictedMode || !options.overlay) return null;
  if (PROTECTED_BUILTIN_VIEWS.has(options.destination)) return null;
  const match = options.overlay.viewReplacements.find((rep) => {
    const target = normalizeReplaceableBuiltin(rep.builtin);
    if (PROTECTED_BUILTIN_VIEWS.has(target)) return false;
    return (
      target === options.destination &&
      isExtensionRunnable(options.extensions, options.overlay, rep.extension)
    );
  });
  return match ?? null;
}
