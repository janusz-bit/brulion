import {
  AlarmClock,
  AtSign,
  BellRing,
  Braces,
  Calendar,
  CheckSquare,
  Code2,
  FileText,
  Hash,
  Heading,
  Heading2,
  Hourglass,
  Image as ImageIcon,
  Link2,
  MessageSquareQuote,
  Minus,
  PlaneTakeoff,
  Plus,
  Puzzle,
  SlidersHorizontal,
  Sparkles,
} from 'lucide-react';
import { useEffect, useRef, type CSSProperties, type ReactNode } from 'react';
import { Kbd } from '@/components';
import type { TranslationKey } from '@/i18n/pl';
import { useI18n } from '@/i18n/useI18n';
import type {
  EditorBlockRefDto,
  EditorHeadingRefDto,
  ExtensionContributionDto,
  ExtensionSummary,
  TagEntry,
  TreePageRef,
  UserMacroEntry,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { fuzzyScore } from './fuzzy';
import { ContributionIcon } from './ShellContributionItems';
import { pointerMoved } from './pointerMoved';

export type AutocompleteKind =
  | 'wikilink'
  | 'tag'
  | 'slash'
  | 'blockref'
  | 'macro'
  | 'mention'
  | 'date'
  | 'heading';

export interface AutocompleteTrigger {
  kind: AutocompleteKind;
  query: string;
  start: number;
  end: number;
  /** For `heading` (`[[Page#...`), the page title before `#`. */
  pageTitle?: string;
  /** For `date` triggers (`📅 `, `⏰! `, …), the leading glyph. */
  dateGlyph?: string;
}

export type SlashSubPicker = 'date' | 'x-embed' | 'youtube-embed' | 'media-embed' | 'social-embed' | null;

export type SlashActionKind =
  | 'todo'
  | 'heading1'
  | 'heading'
  | 'heading3'
  | 'callout'
  | 'callout-tip'
  | 'callout-warning'
  | 'callout-fold'
  | 'quote'
  | 'separator'
  | 'x-embed'
  | 'youtube-embed'
  | 'media-embed'
  | 'social-embed'
  | 'image'
  | 'drawing'
  | 'embed-note'
  | 'block-ref'
  | 'table'
  | 'calc'
  | 'inline-calc'
  | 'query'
  | 'board'
  | 'dataview'
  | 'base'
  | 'mermaid'
  | 'chart'
  | 'math'
  | 'code'
  | 'date-picker'
  | 'today'
  | 'due-date'
  | 'reminder'
  | 'alarm'
  | 'habit'
  | 'workout'
  | 'ai-writing'
  | 'flashcard'
  | 'cloze'
  | 'highlight'
  | 'footnote'
  | 'comment'
  | 'property'
  | 'macro'
  | 'encrypt-inline'
  | 'template'
  | 'extension'
  /** An extension's item of the `/` menu (`slash`) that runs something: `contribution`. */
  | 'contribution';

export interface AutocompleteOption {
  id: string;
  label: string;
  description?: string;
  badge?: string;
  kind: AutocompleteKind;
  insertText?: string;
  action?: SlashActionKind;
  extensionId?: string;
  commandId?: string;
  /** An extension's item of the `/` menu (docs/EXTENSIONS.md "Items of the UI", `slash`). */
  contribution?: ExtensionContributionDto;
  /** Optional caret offset relative to start of `insertText` after insertion. */
  caretOffset?: number;
  /** Optional selection range `[start, end]` relative to start of `insertText` after insertion. */
  selectRange?: [number, number];
  /** Additive Milestone 6A fields */
  group?: string;
  groupLabel?: string;
  preview?: string;
  hint?: string;
  create?: boolean;
  headingLevel?: number;
  glyph?: string;
  /** Metadata for `((` blockref auto-ID creation on accept */
  blockRefPageId?: string;
  blockRefBlockId?: string;
  blockRefExplicitId?: string;
}

/**
 * Computes the caret / selection range inside the block after applying an autocomplete option.
 */
export function computeAutocompleteSelection(
  option: AutocompleteOption,
  beforeLen: number,
  insertLen: number,
): { start: number; end: number } {
  if (option.selectRange) {
    const rawStart = Math.max(0, Math.min(insertLen, option.selectRange[0]));
    const rawEnd = Math.max(rawStart, Math.min(insertLen, option.selectRange[1]));
    return { start: beforeLen + rawStart, end: beforeLen + rawEnd };
  }
  if (option.caretOffset !== undefined) {
    const offset = Math.max(0, Math.min(insertLen, option.caretOffset));
    return { start: beforeLen + offset, end: beforeLen + offset };
  }
  if (option.action === 'code') {
    const offset = Math.min(insertLen, 4);
    return { start: beforeLen + offset, end: beforeLen + offset };
  }
  if (option.action === 'calc' || option.action === 'math') {
    const offset = Math.min(insertLen, 8);
    return { start: beforeLen + offset, end: beforeLen + offset };
  }
  return { start: beforeLen + insertLen, end: beforeLen + insertLen };
}

function addLocalDays(iso: string, days: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  const base = m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : new Date();
  base.setDate(base.getDate() + days);
  const y = base.getFullYear();
  const mo = String(base.getMonth() + 1).padStart(2, '0');
  const d = String(base.getDate()).padStart(2, '0');
  return `${y}-${mo}-${d}`;
}

/**
 * The local date and time an hour from `nowMs`, both read from one moment: at 23:30 it is
 * tomorrow's date at 00:30, never today's date with tomorrow's time.
 */
export function localDateTimePlusHour(nowMs: number = Date.now()): { date: string; time: string } {
  const d = new Date(nowMs + 60 * 60 * 1000);
  const date = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  const time = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  return { date, time };
}

/**
 * Inspects the block text up to the cursor offset and returns an active autocomplete trigger
 * for `[[Page#` (headings), `[[` (wikilinks), `((` (block refs), `{{` (macros), `@` (mentions),
 * inline date signifiers (`📅 `, `⏳ `, `🛫 `, `⏰ `, `⏰! `), `#` (tags), or `/` (slash commands).
 */
export function detectAutocompleteTrigger(text: string, caret: number): AutocompleteTrigger | null {
  const safeCaret = Math.max(0, Math.min(text.length, caret));
  const before = text.slice(0, safeCaret);

  // `[[Page#Heading` (stop once `|` begins a custom display alias)
  const headingMatch = /\[\[([^\]#|\n]+)#([^\]|\n]*)$/.exec(before);
  if (headingMatch) {
    return {
      kind: 'heading',
      pageTitle: (headingMatch[1] ?? '').trim(),
      query: headingMatch[2] ?? '',
      start: headingMatch.index,
      end: safeCaret,
    };
  }

  // `[[Page` (stop once `|` begins a custom display alias)
  const wikiMatch = /\[\[([^\]|\n]*)$/.exec(before);
  if (wikiMatch) {
    return {
      kind: 'wikilink',
      query: wikiMatch[1] ?? '',
      start: wikiMatch.index,
      end: safeCaret,
    };
  }

  // `((block ref`
  const blockRefMatch = /\(\(([^)\n]*)$/.exec(before);
  if (blockRefMatch) {
    return {
      kind: 'blockref',
      query: blockRefMatch[1] ?? '',
      start: blockRefMatch.index,
      end: safeCaret,
    };
  }

  // `{{macro`
  const macroMatch = /\{\{([^}\n]*)$/.exec(before);
  if (macroMatch) {
    return {
      kind: 'macro',
      query: macroMatch[1] ?? '',
      start: macroMatch.index,
      end: safeCaret,
    };
  }

  // Inline date signifier followed by space: `📅 `, `⏳ `, `🛫 `, `⏰! `, `⏰ `
  const dateMatch = /(📅|⏳|🛫|⏰!|⏰)\s([^\n📅⏳🛫⏰]{0,24})$/u.exec(before);
  if (dateMatch) {
    const glyph = dateMatch[1] ?? '📅';
    const query = dateMatch[2] ?? '';
    // Do not keep popping up once a complete ISO date (and optional HH:MM) was already entered
    // + trailing space, nor once the value typed is complete (`📅 2026-12-20`,
    // `⏰ 2026-12-20 16:00`): Enter then splits the block instead of rewriting the value.
    const isReminderGlyph = glyph === '⏰' || glyph === '⏰!';
    const complete = isReminderGlyph
      ? /^\d{4}-\d{2}-\d{2}\s+\d{2}:\d{2}$/.test(query)
      : /^\d{4}-\d{2}-\d{2}$/.test(query);
    if (
      !complete &&
      !/^\d{4}-\d{2}-\d{2}(?:\s+\d{2}:\d{2})?\s+/.test(query) &&
      !/[[\]#@({]/.test(query)
    ) {
      return {
        kind: 'date',
        dateGlyph: glyph,
        query,
        start: dateMatch.index,
        end: safeCaret,
      };
    }
  }

  // `@mention` (dates / pages / people)
  const mentionMatch = /(?:^|\s)@([\p{L}\p{N}_./-]*)$/u.exec(before);
  if (mentionMatch) {
    const query = mentionMatch[1] ?? '';
    return {
      kind: 'mention',
      query,
      start: safeCaret - query.length - 1,
      end: safeCaret,
    };
  }

  // `#tag`
  const tagMatch = /(?:^|\s)#([\p{L}\p{N}_/-]*)$/u.exec(before);
  if (tagMatch) {
    const query = tagMatch[1] ?? '';
    return {
      kind: 'tag',
      query,
      start: safeCaret - query.length - 1,
      end: safeCaret,
    };
  }

  // `/slash`
  const slashMatch = /(?:^|\s)\/([^\s/]*)$/.exec(before);
  if (slashMatch) {
    const query = slashMatch[1] ?? '';
    return {
      kind: 'slash',
      query,
      start: safeCaret - query.length - 1,
      end: safeCaret,
    };
  }

  return null;
}

export interface BuildAutocompleteOptionsInput {
  trigger: AutocompleteTrigger;
  pages: TreePageRef[];
  tags: TagEntry[];
  extensions: ExtensionSummary[];
  todayDate: string;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
  activePageId?: string | null;
  blockRefs?: EditorBlockRefDto[];
  headings?: EditorHeadingRefDto[];
  parsedDateIso?: string | null;
  /** The `HH:MM` the same `dates.parse` result gave (`jutro o 16` → `16:00`), if any. */
  parsedDateTime?: string | null;
  userMacros?: UserMacroEntry[];
  /** The clock "In 1 hour" reads (tests pin it). */
  nowMs?: number;
  /** The extensions' items of the `/` menu (`slash`), as the place shows them. */
  slashItems?: readonly ExtensionContributionDto[];
}

export function buildAutocompleteOptions({
  trigger,
  pages,
  tags,
  extensions,
  todayDate,
  t,
  activePageId,
  blockRefs = [],
  headings = [],
  parsedDateIso = null,
  parsedDateTime = null,
  userMacros = [],
  nowMs,
  slashItems = [],
}: BuildAutocompleteOptionsInput): AutocompleteOption[] {
  const query = trigger.query.trim();

  if (trigger.kind === 'heading') {
    const pageTitle = trigger.pageTitle ?? '';
    const filtered = query
      ? headings.filter((h) => fuzzyScore(query, h.heading) > 0)
      : headings;
    return filtered.slice(0, 12).map((h, idx) => ({
      id: `heading-${h.pageId}-${idx}`,
      label: h.heading,
      badge: `H${h.level}`,
      headingLevel: h.level,
      kind: 'heading',
      insertText: `[[${h.pageTitle || pageTitle}#${h.heading}]]`,
    }));
  }

  if (trigger.kind === 'blockref') {
    const filtered = query
      ? blockRefs.filter(
          (b) =>
            b.text.toLowerCase().includes(query.toLowerCase()) ||
            b.pageTitle.toLowerCase().includes(query.toLowerCase()) ||
            (b.explicitId ?? '').toLowerCase().includes(query.toLowerCase()),
        )
      : blockRefs;

    const thisPage = filtered.filter((b) => activePageId && b.pageId === activePageId);
    const otherPages = filtered.filter((b) => !activePageId || b.pageId !== activePageId);

    const mapRef = (
      b: EditorBlockRefDto,
      group: string,
      groupLabel: string,
    ): AutocompleteOption => ({
      id: `bref-${b.pageId}-${b.blockId}`,
      label: b.pageTitle,
      preview: b.text,
      badge: b.explicitId ? `^${b.explicitId}` : undefined,
      hint: b.explicitId ? undefined : t('autocompleteAutoCreateId'),
      group,
      groupLabel,
      kind: 'blockref',
      insertText: b.explicitId ? `((${b.explicitId}))` : `((${b.blockId}))`,
      blockRefPageId: b.pageId,
      blockRefBlockId: b.blockId,
      blockRefExplicitId: b.explicitId,
    });

    return [
      ...thisPage.slice(0, 5).map((b) => mapRef(b, 'this-page', t('autocompleteGroupThisPage'))),
      ...otherPages.slice(0, 7).map((b) => mapRef(b, 'other-pages', t('autocompleteGroupOtherPages'))),
    ];
  }

  if (trigger.kind === 'macro') {
    const userMacroOptions: Array<AutocompleteOption & { keywords: string[] }> = userMacros.map(
      (m) => ({
        id: `macro-user-${m.id}`,
        label: `{{${m.trigger}}}`,
        description: m.description || m.name || m.body.slice(0, 64),
        group: 'macro-user',
        groupLabel: t('userMacroAcGroupUser'),
        kind: 'macro',
        insertText: `{{${m.trigger}}}`,
        keywords: [m.trigger, m.name, m.description, m.body],
      }),
    );

    const extMacroOptions: Array<AutocompleteOption & { keywords: string[] }> = extensions
      .filter((ext) => ext.enabled)
      .flatMap((ext) =>
        (ext.commands ?? []).map((cmd) => ({
          id: `macro-ext-${ext.id}-${cmd.id}`,
          label: `{{ext:${ext.id}/${cmd.id}}}`,
          description: `${ext.name}: ${cmd.title}`,
          group: 'macro-ext',
          groupLabel: t('userMacroAcGroupExt'),
          kind: 'macro',
          insertText: `{{ext:${ext.id}/${cmd.id}}}`,
          keywords: [ext.id, ext.name, cmd.id, cmd.title, 'ext'],
        })),
      );

    const macros: Array<AutocompleteOption & { keywords: string[] }> = [
      ...userMacroOptions,
      ...extMacroOptions,
      {
        id: 'macro-embed-block',
        label: '{{embed ((…))}}',
        description: t('autocompleteBlockRefTitle'),
        group: 'embeds',
        groupLabel: t('autocompleteGroupEmbeds'),
        kind: 'macro',
        insertText: '{{embed (())}}',
        keywords: ['embed', 'block', 'transclude'],
      },
      {
        id: 'macro-embed-page',
        label: '{{embed [[…]]}}',
        description: t('autocompletePagesTitle'),
        group: 'embeds',
        groupLabel: t('autocompleteGroupEmbeds'),
        kind: 'macro',
        insertText: '{{embed [[]]}}',
        keywords: ['embed', 'page', 'note'],
      },
      {
        id: 'macro-query',
        label: '{{query}}',
        description: 'Inline query block',
        group: 'queries',
        groupLabel: t('autocompleteGroupQueries'),
        kind: 'macro',
        insertText: '{{query (and )}}',
        keywords: ['query', 'search', 'filter'],
      },
      {
        id: 'macro-renderer-toc',
        label: '{{renderer :toc}}',
        description: 'Table of contents',
        group: 'queries',
        groupLabel: t('autocompleteGroupQueries'),
        kind: 'macro',
        insertText: '{{renderer :toc}}',
        keywords: ['renderer', 'toc', 'outline'],
      },
      {
        id: 'macro-cards',
        label: '{{cards}}',
        description: 'Flashcards deck widget',
        group: 'other',
        groupLabel: t('autocompleteGroupOther'),
        kind: 'macro',
        insertText: '{{cards}}',
        keywords: ['cards', 'flashcards', 'srs'],
      },
      {
        id: 'macro-video',
        label: '{{video}}',
        description: 'Embed video URL',
        group: 'other',
        groupLabel: t('autocompleteGroupOther'),
        kind: 'macro',
        insertText: '{{video }}',
        keywords: ['video', 'youtube', 'vimeo', 'loom', 'media'],
      },
    ];
    return query
      ? macros.filter(
          (m) =>
            fuzzyScore(query, m.label) > 0 ||
            m.keywords.some((kw) => fuzzyScore(query, kw) > 0),
        )
      : macros;
  }

  if (trigger.kind === 'date') {
    const glyph = trigger.dateGlyph ?? '📅';
    const isReminder = glyph === '⏰' || glyph === '⏰!';
    const tomorrow = addLocalDays(todayDate, 1);
    const nextWeek = addLocalDays(todayDate, 7);
    const inHour = localDateTimePlusHour(nowMs);

    const rows: AutocompleteOption[] = [
      {
        id: 'date-today',
        label: t('autocompleteDateToday'),
        badge: isReminder ? `${todayDate} 09:00` : todayDate,
        glyph,
        kind: 'date',
        insertText: isReminder ? `${glyph} ${todayDate} 09:00 ` : `${glyph} ${todayDate} `,
      },
      {
        id: 'date-tomorrow',
        label: t('autocompleteDateTomorrow'),
        badge: isReminder ? `${tomorrow} 09:00` : tomorrow,
        glyph,
        kind: 'date',
        insertText: isReminder ? `${glyph} ${tomorrow} 09:00 ` : `${glyph} ${tomorrow} `,
      },
      {
        id: 'date-next-week',
        label: t('autocompleteDateNextWeek'),
        badge: isReminder ? `${nextWeek} 09:00` : nextWeek,
        glyph,
        kind: 'date',
        insertText: isReminder ? `${glyph} ${nextWeek} 09:00 ` : `${glyph} ${nextWeek} `,
      },
    ];
    if (isReminder) {
      rows.push({
        id: 'date-in-hour',
        label: t('autocompleteDateInHour'),
        badge: `${inHour.date} ${inHour.time}`,
        glyph,
        kind: 'date',
        insertText: `${glyph} ${inHour.date} ${inHour.time} `,
      });
    }
    // A reminder keeps the time the phrase gave (`⏰ jutro o 16` → `⏰ 2026-12-13 16:00`).
    const parsedValue =
      parsedDateIso && isReminder && parsedDateTime
        ? `${parsedDateIso} ${parsedDateTime}`
        : parsedDateIso;
    if (
      parsedDateIso &&
      parsedValue &&
      (parsedValue !== parsedDateIso ||
        (parsedDateIso !== todayDate && parsedDateIso !== tomorrow && parsedDateIso !== nextWeek))
    ) {
      rows.unshift({
        id: `date-parsed-${parsedValue}`,
        label: query || parsedValue,
        badge: parsedValue,
        glyph,
        kind: 'date',
        insertText: `${glyph} ${parsedValue} `,
      });
    }
    return query
      ? rows.filter(
          (r) =>
            r.id.startsWith('date-parsed-') ||
            fuzzyScore(query, r.label) > 0 ||
            (r.badge ?? '').includes(query),
        )
      : rows;
  }

  if (trigger.kind === 'mention') {
    const yesterday = addLocalDays(todayDate, -1);
    const tomorrow = addLocalDays(todayDate, 1);
    const nextWeek = addLocalDays(todayDate, 7);
    const dateOptions: AutocompleteOption[] = [
      {
        id: 'mention-today',
        label: t('autocompleteDateToday'),
        badge: todayDate,
        group: 'dates',
        groupLabel: t('autocompleteGroupDates'),
        kind: 'mention',
        insertText: `[[${todayDate}]] `,
      },
      {
        id: 'mention-tomorrow',
        label: t('autocompleteDateTomorrow'),
        badge: tomorrow,
        group: 'dates',
        groupLabel: t('autocompleteGroupDates'),
        kind: 'mention',
        insertText: `[[${tomorrow}]] `,
      },
      {
        id: 'mention-yesterday',
        label: t('autocompleteDateYesterday'),
        badge: yesterday,
        group: 'dates',
        groupLabel: t('autocompleteGroupDates'),
        kind: 'mention',
        insertText: `[[${yesterday}]] `,
      },
      {
        id: 'mention-next-week',
        label: t('autocompleteDateNextWeek'),
        badge: nextWeek,
        group: 'dates',
        groupLabel: t('autocompleteGroupDates'),
        kind: 'mention',
        insertText: `[[${nextWeek}]] `,
      },
    ];
    if (parsedDateIso) {
      dateOptions.unshift({
        id: `mention-parsed-${parsedDateIso}`,
        label: query || parsedDateIso,
        badge: parsedDateIso,
        group: 'dates',
        groupLabel: t('autocompleteGroupDates'),
        kind: 'mention',
        insertText: `[[${parsedDateIso}]] `,
      });
    }

    const matchedDates = query
      ? dateOptions.filter(
          (d) =>
            d.id.startsWith('mention-parsed-') ||
            fuzzyScore(query, d.label) > 0 ||
            (d.badge ?? '').includes(query),
        )
      : dateOptions;

    const peoplePages = pages.filter((p) => /people|osoby|personen|contacts/i.test(p.folderName));
    const regularPages = pages.filter((p) => !/people|osoby|personen|contacts/i.test(p.folderName));

    const matchPageList = (list: TreePageRef[], group: string, groupLabel: string) =>
      (query ? list.filter((p) => fuzzyScore(query, p.title) > 0) : list)
        .slice(0, 4)
        .map((p) => ({
          id: `mention-${group}-${p.id}`,
          label: p.title,
          description: p.folderName,
          group,
          groupLabel,
          kind: 'mention' as const,
          insertText: `[[${p.title}]] `,
        }));

    return [
      ...matchedDates,
      ...matchPageList(peoplePages, 'people', t('autocompleteGroupPeople')),
      ...matchPageList(regularPages, 'pages', t('autocompleteGroupPages')),
    ].slice(0, 12);
  }

  if (trigger.kind === 'wikilink') {
    const seen = new Set<string>();
    const uniquePages = pages.filter((p) => {
      if (seen.has(p.id)) return false;
      seen.add(p.id);
      return true;
    });

    const scored = query
      ? uniquePages
          .map((page) => ({
            page,
            score: Math.max(fuzzyScore(query, page.title), fuzzyScore(query, page.folderName)),
          }))
          .filter((item) => item.score > 0)
          .sort((a, b) => b.score - a.score)
          .map((item) => item.page)
      : uniquePages;

    const options: AutocompleteOption[] = scored.slice(0, 8).map((page) => ({
      id: `wiki-${page.id}`,
      label: page.title,
      description: page.folderName,
      group: 'pages',
      groupLabel: t('autocompleteGroupPages'),
      kind: 'wikilink',
      insertText: `[[${page.title}]]`,
    }));

    // Aliases from headings metadata if any match
    if (query) {
      const aliasSeen = new Set<string>();
      for (const h of headings) {
        if (!h.alias || aliasSeen.has(h.alias)) continue;
        if (fuzzyScore(query, h.alias) > 0) {
          aliasSeen.add(h.alias);
          options.push({
            id: `wiki-alias-${h.pageId}-${h.alias}`,
            label: h.alias,
            hint: t('autocompleteAliasOf', { page: h.pageTitle }),
            group: 'aliases',
            groupLabel: t('autocompleteGroupAliases'),
            kind: 'wikilink',
            insertText: `[[${h.pageTitle}|${h.alias}]]`,
          });
        }
      }

      const exact = uniquePages.some((p) => p.title.toLowerCase() === query.toLowerCase());
      if (!exact) {
        options.push({
          id: 'create-page',
          label: t('autocompleteCreatePage', { title: query }),
          kind: 'wikilink',
          create: true,
          insertText: `[[${query}]]`,
        });
      }
    }

    return options;
  }

  if (trigger.kind === 'tag') {
    const scored = query
      ? tags
          .map((tag) => ({ tag, score: fuzzyScore(query, tag.name) }))
          .filter((item) => item.score > 0)
          .sort((a, b) => b.score - a.score)
          .map((item) => item.tag)
      : tags;

    return scored.slice(0, 8).map((tag) => ({
      id: `tag-${tag.name}`,
      label: `#${tag.name}`,
      badge: String(tag.count),
      kind: 'tag',
      insertText: `#${tag.name} `,
    }));
  }

  // Slash commands — organized by category so browsing `/` reveals every Brulion capability.
  const grpBasics = t('slashGroupBasics');
  const grpMedia = t('slashGroupMedia');
  const grpBlocks = t('slashGroupBlocks');
  const grpDates = t('slashGroupDates');
  const grpNotes = t('slashGroupNotes');
  const grpExtensions = t('slashGroupExtensions');

  const habitInsert = t('slashHabitInsert');
  const workoutInsert = t('slashWorkoutInsert');
  const habitValueStart = habitInsert.indexOf(':: ');
  const habitSelectRange: [number, number] | undefined =
    habitValueStart >= 0 ? [habitValueStart + 3, habitInsert.length] : undefined;

  const builtIn: Array<AutocompleteOption & { keywords: string[] }> = [
    // ── Basics & structure ──
    {
      id: 'slash-todo',
      label: t('slashTodoTitle'),
      description: t('slashTodoDesc'),
      badge: 'TODO',
      kind: 'slash',
      action: 'todo',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['todo', 'task', 'zadanie', 'aufgabe', 'checkbox'],
    },
    {
      id: 'slash-heading',
      label: t('slashHeadingTitle'),
      description: t('slashHeadingDesc'),
      badge: '##',
      kind: 'slash',
      action: 'heading',
      insertText: '## ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['heading', 'h2', 'naglowek', 'uberschrift', 'title'],
    },
    {
      id: 'slash-heading-1',
      label: t('slashHeading1Title'),
      description: t('slashHeading1Desc'),
      badge: '#',
      kind: 'slash',
      action: 'heading1',
      insertText: '# ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['h1', 'heading1', 'tytul', 'naglowek 1', 'uberschrift 1'],
    },
    {
      id: 'slash-heading-3',
      label: t('slashHeading3Title'),
      description: t('slashHeading3Desc'),
      badge: '###',
      kind: 'slash',
      action: 'heading3',
      insertText: '### ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['h3', 'heading3', 'podtytul', 'naglowek 3', 'uberschrift 3'],
    },
    {
      id: 'slash-callout',
      label: t('slashCalloutTitle'),
      description: t('slashCalloutDesc'),
      badge: 'NOTE',
      kind: 'slash',
      action: 'callout',
      insertText: '> [!NOTE] ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['callout', 'note', 'ramka', 'uwaga', 'hinweis', 'admonition'],
    },
    {
      id: 'slash-callout-tip',
      label: t('slashCalloutTipTitle'),
      description: t('slashCalloutTipDesc'),
      badge: 'TIP',
      kind: 'slash',
      action: 'callout-tip',
      insertText: '> [!TIP] ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['tip', 'wskazowka', 'tipp', 'callout tip', 'ramka wskazowka'],
    },
    {
      id: 'slash-callout-warning',
      label: t('slashCalloutWarningTitle'),
      description: t('slashCalloutWarningDesc'),
      badge: 'WARN',
      kind: 'slash',
      action: 'callout-warning',
      insertText: '> [!WARNING] ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['warning', 'ostrzezenie', 'warnung', 'alert', 'callout warning'],
    },
    {
      id: 'slash-callout-fold',
      label: t('slashCalloutFoldTitle'),
      description: t('slashCalloutFoldDesc'),
      badge: 'FOLD',
      kind: 'slash',
      action: 'callout-fold',
      insertText: '> [!NOTE]- ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['fold', 'collapsible', 'toggle', 'zwijana', 'ukryj', 'klappbar', 'spoiler'],
    },
    {
      id: 'slash-quote',
      label: t('slashQuoteTitle'),
      description: t('slashQuoteDesc'),
      badge: '>',
      kind: 'slash',
      action: 'quote',
      insertText: '> ',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['quote', 'blockquote', 'cytat', 'zitat'],
    },
    {
      id: 'slash-separator',
      label: t('slashSeparatorTitle'),
      description: t('slashSeparatorDesc'),
      badge: '---',
      kind: 'slash',
      action: 'separator',
      insertText: '---',
      group: 'basics',
      groupLabel: grpBasics,
      keywords: ['separator', 'divider', 'hr', 'linia', 'trennlinie'],
    },

    // ── Media & embeds ──
    {
      id: 'slash-x-embed',
      label: t('slashXEmbedTitle'),
      description: t('slashXEmbedDesc'),
      badge: 'X',
      kind: 'slash',
      action: 'x-embed',
      group: 'media',
      groupLabel: grpMedia,
      keywords: [
        'x',
        'twitter',
        'tweet',
        'post',
        'x.com',
        'embed x',
        'post z x',
        'osadz post',
        'wpis',
      ],
    },
    {
      id: 'slash-youtube-embed',
      label: t('slashYouTubeTitle'),
      description: t('slashYouTubeDesc'),
      badge: 'YT',
      kind: 'slash',
      action: 'youtube-embed',
      group: 'media',
      groupLabel: grpMedia,
      keywords: [
        'yt',
        'youtube',
        'video',
        'film',
        'filmik',
        'wideo',
        'youtu.be',
        'shorts',
        'embed video',
      ],
    },
    {
      id: 'slash-media-embed',
      label: t('slashMediaTitle'),
      description: t('slashMediaDesc'),
      badge: 'MEDIA',
      kind: 'slash',
      action: 'media-embed',
      group: 'media',
      groupLabel: grpMedia,
      keywords: [
        'media',
        'vimeo',
        'spotify',
        'soundcloud',
        'loom',
        'audio',
        'podcast',
        'muzyka',
        'music',
        'track',
        'utwor',
        'utwór',
        'player',
        'odtwarzacz',
        'embed media',
      ],
    },
    {
      id: 'slash-social-embed',
      label: t('slashSocialTitle'),
      description: t('slashSocialDesc'),
      badge: 'EMBED',
      kind: 'slash',
      action: 'social-embed',
      group: 'media',
      groupLabel: grpMedia,
      keywords: [
        'bluesky',
        'bsky',
        'reddit',
        'codepen',
        'figma',
        'social',
        'developer',
        'design',
        'prototype',
        'pen',
        'code',
        'kod',
        'makieta',
        'embed social',
      ],
    },
    {
      id: 'slash-image',
      label: t('slashImageTitle'),
      description: t('slashImageDesc'),
      badge: 'IMG',
      kind: 'slash',
      action: 'image',
      group: 'media',
      groupLabel: grpMedia,
      keywords: [
        'image',
        'img',
        'photo',
        'picture',
        'obraz',
        'obrazek',
        'zdjecie',
        'zdjęcie',
        'grafika',
        'foto',
        'bild',
      ],
    },
    {
      id: 'slash-drawing',
      label: t('slashDrawingTitle'),
      description: t('slashDrawingDesc'),
      badge: 'SVG',
      kind: 'slash',
      action: 'drawing',
      group: 'media',
      groupLabel: grpMedia,
      keywords: ['draw', 'drawing', 'svg', 'sketch', 'rysunek', 'szkic', 'zeichnung', 'excalidraw'],
    },
    {
      id: 'slash-embed-note',
      label: t('slashEmbedNoteTitle'),
      description: t('slashEmbedNoteDesc'),
      badge: '![[]]',
      kind: 'slash',
      action: 'embed-note',
      insertText: '![[]]',
      caretOffset: 3,
      group: 'media',
      groupLabel: grpMedia,
      keywords: ['embed', 'transclusion', 'osadz notatke', 'osadz strone', 'einbetten', 'wiki'],
    },
    {
      id: 'slash-block-ref',
      label: t('slashBlockRefTitle'),
      description: t('slashBlockRefDesc'),
      badge: '(())',
      kind: 'slash',
      action: 'block-ref',
      insertText: '(())',
      caretOffset: 2,
      group: 'media',
      groupLabel: grpMedia,
      keywords: ['blockref', 'block', 'odnosnik', 'referencja', 'blockverweis', 'link bloku'],
    },

    // ── Data, formulas & dynamic blocks ──
    {
      id: 'slash-table',
      label: t('slashTableTitle'),
      description: t('slashTableDesc'),
      badge: 'TABLE',
      kind: 'slash',
      action: 'table',
      insertText: '| Item | Value |\n| --- | --: |\n| A | 10 |\n| B | 20 |\n| Total | =sum(above) |',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['table', 'tabela', 'tabelle', 'spreadsheet', 'arkusz', 'sum'],
    },
    {
      id: 'slash-calc',
      label: t('slashCalcTitle'),
      description: t('slashCalcDesc'),
      badge: 'calc',
      kind: 'slash',
      action: 'calc',
      insertText: '```calc\n\n```',
      caretOffset: 8,
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['calc', 'calculator', 'kalkulator', 'rechner', 'obliczenia', 'formula'],
    },
    {
      id: 'slash-inline-calc',
      label: t('slashInlineCalcTitle'),
      description: t('slashInlineCalcDesc'),
      badge: '`=`',
      kind: 'slash',
      action: 'inline-calc',
      insertText: '`= `',
      caretOffset: 3,
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['inline calc', 'wynik', 'obliczenie', 'wyrazenie', 'expr', 'ergebnis'],
    },
    {
      id: 'slash-query',
      label: t('slashQueryTitle'),
      description: t('slashQueryDesc'),
      badge: 'query',
      kind: 'slash',
      action: 'query',
      insertText: '```query\ntype:tasks status:open sort:due\n```',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['query', 'zapytanie', 'abfrage', 'filter', 'filtr', 'live tasks'],
    },
    {
      id: 'slash-board',
      label: t('slashBoardTitle'),
      description: t('slashBoardDesc'),
      badge: 'board',
      kind: 'slash',
      action: 'board',
      insertText: '```query\ntype:tasks view:board\n```',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['board', 'kanban', 'tablica', 'kolumny', 'spalten'],
    },
    {
      id: 'slash-dataview',
      label: t('slashDataviewTitle'),
      description: t('slashDataviewDesc'),
      badge: 'DQL',
      kind: 'slash',
      action: 'dataview',
      insertText: '```dataview\nTABLE status\nFROM #brulion\n```',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['dataview', 'dql', 'live query', 'tabela dataview'],
    },
    {
      id: 'slash-base',
      label: t('slashBaseTitle'),
      description: t('slashBaseDesc'),
      badge: 'base',
      kind: 'slash',
      action: 'base',
      insertText:
        '```base\nfilters:\n  and:\n    - file.ext == "md"\nviews:\n  - type: table\n    name: Table\n    order: [file.name, tags]\n```',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['base', 'bases', 'database', 'baza', 'baza danych', 'datenbank', 'cards'],
    },
    {
      id: 'slash-mermaid',
      label: t('slashMermaidTitle'),
      description: t('slashMermaidDesc'),
      badge: 'diagram',
      kind: 'slash',
      action: 'mermaid',
      insertText: '```mermaid\nflowchart TD\n  A --> B\n```',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['mermaid', 'diagram', 'flowchart', 'schemat', 'sequence'],
    },
    {
      id: 'slash-chart',
      label: t('slashChartTitle'),
      description: t('slashChartDesc'),
      badge: 'chart',
      kind: 'slash',
      action: 'chart',
      insertText:
        '| Label | Value |\n| --- | --: |\n| A | 10 |\n| B | 20 |\n| C | 15 |\n\n```chart\ntype: bar\nx: Label\ny: Value\n```',
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['chart', 'wykres', 'diagramm', 'bar', 'line', 'pie'],
    },
    {
      id: 'slash-math',
      label: t('slashMathTitle'),
      description: t('slashMathDesc'),
      badge: 'LaTeX',
      kind: 'slash',
      action: 'math',
      insertText: '```math\n\n```',
      caretOffset: 8,
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['math', 'latex', 'katex', 'wzor', 'rownanie', 'matematyka', 'formel'],
    },
    {
      id: 'slash-code',
      label: t('slashCodeTitle'),
      description: t('slashCodeDesc'),
      badge: '```',
      kind: 'slash',
      action: 'code',
      insertText: '```\n\n```',
      caretOffset: 4,
      group: 'blocks',
      groupLabel: grpBlocks,
      keywords: ['code', 'kod', 'fence', 'snippet', 'blok kodu'],
    },

    // ── Dates, reminders & tracking ──
    {
      id: 'slash-date-picker',
      label: t('slashDatePickerTitle'),
      description: t('slashDatePickerDesc'),
      kind: 'slash',
      action: 'date-picker',
      group: 'dates',
      groupLabel: grpDates,
      keywords: [
        'date',
        'data',
        'termin',
        'reminder',
        'przypomnienie',
        'alarm',
        'jutro',
        'tomorrow',
        'morgen',
        'schedule',
      ],
    },
    {
      id: 'slash-today',
      label: t('slashTodayTitle'),
      description: t('slashTodayDesc'),
      badge: todayDate,
      kind: 'slash',
      action: 'today',
      insertText: todayDate,
      group: 'dates',
      groupLabel: grpDates,
      keywords: ['today', 'dzis', 'dzisiaj', 'heute', 'datum'],
    },
    {
      id: 'slash-due-date',
      label: t('slashDueDateTitle'),
      description: t('slashDueDateDesc'),
      badge: '📅',
      kind: 'slash',
      action: 'due-date',
      insertText: '📅 ',
      group: 'dates',
      groupLabel: grpDates,
      keywords: ['due', 'deadline', 'termin zadania', 'fallig', 'do kiedy'],
    },
    {
      id: 'slash-reminder',
      label: t('slashReminderTitle'),
      description: t('slashReminderDesc'),
      badge: '⏰',
      kind: 'slash',
      action: 'reminder',
      insertText: '⏰ ',
      group: 'dates',
      groupLabel: grpDates,
      keywords: ['remind', 'przypomnij', 'erinnerung', 'notification', 'powiadomienie'],
    },
    {
      id: 'slash-alarm',
      label: t('slashAlarmTitle'),
      description: t('slashAlarmDesc'),
      badge: '⏰!',
      kind: 'slash',
      action: 'alarm',
      insertText: '⏰! ',
      group: 'dates',
      groupLabel: grpDates,
      keywords: ['alarm', 'budzik', 'wecker', 'dzwonek', 'glosny'],
    },
    {
      id: 'slash-habit',
      label: t('slashHabitTitle'),
      description: t('slashHabitDesc'),
      badge: 'habit::',
      kind: 'slash',
      action: 'habit',
      insertText: habitInsert,
      selectRange: habitSelectRange,
      group: 'dates',
      groupLabel: grpDates,
      keywords: ['habit', 'nawyk', 'nawyki', 'gewohnheit', 'rutyna', 'tracker'],
    },
    {
      id: 'slash-workout',
      label: t('slashWorkoutTitle'),
      description: t('slashWorkoutDesc'),
      badge: workoutInsert.trim(),
      kind: 'slash',
      action: 'workout',
      insertText: workoutInsert,
      group: 'dates',
      groupLabel: grpDates,
      keywords: ['workout', 'trening', 'gym', 'training', 'cwiczenia', 'exercise'],
    },

    // ── Note tools, learning & privacy ──
    {
      id: 'slash-ai',
      label: t('blockMenuAiWriting'),
      description: t('writingTitle'),
      badge: 'AI',
      kind: 'slash',
      action: 'ai-writing',
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['ai', 'writing', 'rewrite', 'summarize', 'asystent', 'pisanie', 'ki'],
    },
    {
      id: 'slash-flashcard',
      label: t('slashFlashcardTitle'),
      description: t('slashFlashcardDesc'),
      badge: '::',
      kind: 'slash',
      action: 'flashcard',
      insertText: ' :: ',
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['flashcard', 'card', 'fiszka', 'fiszki', 'srs', 'anki', 'lernkarte', 'lernkarten'],
    },
    {
      id: 'slash-cloze',
      label: t('slashClozeTitle'),
      description: t('slashClozeDesc'),
      badge: 'c1::',
      kind: 'slash',
      action: 'cloze',
      insertText: '{{c1::}}',
      caretOffset: 6,
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['cloze', 'luka', 'luki', 'luckentext', 'anki cloze', 'uzupelnianka'],
    },
    {
      id: 'slash-highlight',
      label: t('slashHighlightTitle'),
      description: t('slashHighlightDesc'),
      badge: '==',
      kind: 'slash',
      action: 'highlight',
      insertText: '====',
      caretOffset: 2,
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['highlight', 'mark', 'zakreslenie', 'podswietlenie', 'markierung'],
    },
    {
      id: 'slash-footnote',
      label: t('slashFootnoteTitle'),
      description: t('slashFootnoteDesc'),
      badge: '^[]',
      kind: 'slash',
      action: 'footnote',
      insertText: '^[]',
      caretOffset: 2,
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['footnote', 'przypis', 'fussnote', 'odnosnik dolny'],
    },
    {
      id: 'slash-comment',
      label: t('slashCommentTitle'),
      description: t('slashCommentDesc'),
      badge: '%%',
      kind: 'slash',
      action: 'comment',
      insertText: '%%%%',
      caretOffset: 2,
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['comment', 'hidden', 'komentarz', 'ukryty', 'kommentar'],
    },
    {
      id: 'slash-property',
      label: t('slashPropertyTitle'),
      description: t('slashPropertyDesc'),
      badge: 'key::',
      kind: 'slash',
      action: 'property',
      insertText: 'key:: ',
      selectRange: [0, 3],
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['property', 'meta', 'field', 'wlasciwosc', 'pole', 'eigenschaft'],
    },
    {
      id: 'slash-macro',
      label: t('slashMacroTitle'),
      description: t('slashMacroDesc'),
      badge: '{{}}',
      kind: 'slash',
      action: 'macro',
      insertText: '{{}}',
      caretOffset: 2,
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['macro', 'makro', 'snippet', 'expand', 'skrot'],
    },
    {
      id: 'slash-encrypt',
      label: t('slashEncryptTitle'),
      description: t('slashEncryptDesc'),
      badge: 'AES',
      kind: 'slash',
      action: 'encrypt-inline',
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['encrypt', 'secret', 'szyfruj', 'szyfrowanie', 'haslo', 'verschlusseln', 'geheim'],
    },
    {
      id: 'slash-template',
      label: t('slashTemplateTitle'),
      description: t('slashTemplateDesc'),
      badge: 'TPL',
      kind: 'slash',
      action: 'template',
      group: 'notes',
      groupLabel: grpNotes,
      keywords: ['template', 'szablon', 'vorlage', 'wzorzec'],
    },
  ];

  const extCommands: Array<AutocompleteOption & { keywords: string[] }> = extensions
    .filter((ext) => ext.enabled)
    .flatMap((ext) =>
      ext.commands.map((cmd) => ({
        id: `slash-ext-${ext.id}-${cmd.id}`,
        label: `${ext.name}: ${cmd.title}`,
        description: t('slashExtPrefix'),
        kind: 'slash' as const,
        action: 'extension' as const,
        extensionId: ext.id,
        commandId: cmd.id,
        group: 'extensions',
        groupLabel: grpExtensions,
        keywords: [ext.name, cmd.title, 'extension', 'rozszerzenie', 'erweiterung'],
      })),
    );

  // The extensions' own entries, found by their label as the others: `insert` writes its Markdown
  // in place of the typed `/…`, anything else is run on the block (`ctx.block`).
  const contributed: Array<AutocompleteOption & { keywords: string[] }> = slashItems.map(
    (item) => ({
      id: `slash-contrib-${item.extension}-${item.id}`,
      label: item.label,
      description: item.extensionTitle,
      kind: 'slash' as const,
      contribution: item,
      ...(item.actionKind === 'insert'
        ? { insertText: item.target ?? '' }
        : { action: 'contribution' as const }),
      group: 'extensions',
      groupLabel: grpExtensions,
      keywords: [item.label, item.extensionTitle],
    }),
  );

  const all = [...builtIn, ...contributed, ...extCommands];
  const filtered = query
    ? all
        .map((item) => ({
          item,
          score: Math.max(
            fuzzyScore(query, item.label),
            fuzzyScore(query, item.description ?? ''),
            ...item.keywords.map((kw) => fuzzyScore(query, kw)),
          ),
        }))
        .filter((entry) => entry.score > 0)
        .sort((a, b) => b.score - a.score)
        .map((entry) => entry.item)
    : all;

  return filtered;
}

export interface EditorAutocompleteProps {
  trigger: AutocompleteTrigger;
  options: AutocompleteOption[];
  selectedIndex: number;
  onHighlight: (index: number) => void;
  onSelect: (option: AutocompleteOption) => void;
  onManageMacros?: (query: string) => void;
  unknownHeadingPage?: boolean;
}

function iconForOption(option: AutocompleteOption): ReactNode {
  if (option.create) return <Plus size={14} />;
  if (option.kind === 'wikilink') return <FileText size={14} />;
  if (option.kind === 'heading') return <Heading size={14} />;
  if (option.kind === 'blockref') return <Link2 size={14} />;
  if (option.kind === 'macro') return <Braces size={14} />;
  if (option.kind === 'date') {
    // The token's own emoji stays in the note; the list draws its icon (DESIGN.md "Shapes").
    switch (option.glyph) {
      case '⏰':
        return <AlarmClock size={14} />;
      case '⏰!':
        return <BellRing size={14} />;
      case '⏳':
        return <Hourglass size={14} />;
      case '🛫':
        return <PlaneTakeoff size={14} />;
      default:
        return <Calendar size={14} />;
    }
  }
  if (option.kind === 'mention') {
    return option.group === 'dates' ? <Calendar size={14} /> : <AtSign size={14} />;
  }
  if (option.kind === 'tag') return <Hash size={14} />;
  if (option.contribution) return <ContributionIcon name={option.contribution.icon} size={14} />;
  switch (option.action) {
    case 'todo':
      return <CheckSquare size={14} />;
    case 'ai-writing':
      return <Sparkles size={14} />;
    case 'heading':
    case 'heading1':
    case 'heading3':
      return <Heading2 size={14} />;
    case 'code':
      return <Code2 size={14} />;
    case 'callout':
      return <MessageSquareQuote size={14} />;
    case 'today':
      return <Calendar size={14} />;
    case 'date-picker':
      return <AlarmClock size={14} />;
    case 'image':
      return <ImageIcon size={14} />;
    case 'separator':
      return <Minus size={14} />;
    case 'extension':
      return <Puzzle size={14} />;
    default:
      return <FileText size={14} />;
  }
}

function renderPreviewWithMatch(preview: string, query: string): ReactNode {
  const q = query.trim();
  if (!q) return preview;
  const idx = preview.toLowerCase().indexOf(q.toLowerCase());
  if (idx < 0) return preview;
  return (
    <>
      {preview.slice(0, idx)}
      <span className="editor-autocomplete__match">{preview.slice(idx, idx + q.length)}</span>
      {preview.slice(idx + q.length)}
    </>
  );
}

export function EditorAutocomplete({
  trigger,
  options,
  selectedIndex,
  onHighlight,
  onSelect,
  onManageMacros,
  unknownHeadingPage = false,
}: EditorAutocompleteProps) {
  const { t } = useI18n();
  const openMacroManager = useAppStore((s) => s.openMacroManager);
  const handledMouseDownIdRef = useRef<string | null>(null);

  useEffect(() => {
    if (typeof window === 'undefined') return;
    const clearHandled = () => {
      queueMicrotask(() => {
        handledMouseDownIdRef.current = null;
      });
    };
    window.addEventListener('mouseup', clearHandled);
    return () => window.removeEventListener('mouseup', clearHandled);
  }, []);

  const headerTitle = (() => {
    switch (trigger.kind) {
      case 'wikilink':
        return t('autocompletePagesTitle');
      case 'heading':
        return t('autocompleteHeadingTitle');
      case 'blockref':
        return t('autocompleteBlockRefTitle');
      case 'macro':
        return t('autocompleteMacroTitle');
      case 'mention':
        return t('autocompleteMentionTitle');
      case 'date':
        return t('autocompleteDateTitle');
      case 'tag':
        return t('autocompleteTagsTitle');
      default:
        return t('autocompleteSlashTitle');
    }
  })();

  const emptyMessage = (() => {
    if (trigger.kind === 'heading' && unknownHeadingPage) return t('autocompleteHeadingNoPage');
    if (trigger.kind === 'blockref' && !trigger.query.trim()) {
      return t('autocompleteBlockRefPrompt');
    }
    return t('autocompleteEmpty');
  })();

  const hasGroups = options.some((opt) => Boolean(opt.group));

  const renderOption = (option: AutocompleteOption, index: number) => {
    const active = index === selectedIndex;
    const isHeading = option.kind === 'heading' && option.headingLevel != null;
    const style = isHeading
      ? ({ '--h-level': option.headingLevel } as CSSProperties)
      : undefined;

    return (
      <button
        key={option.id}
        id={`editor-ac-opt-${index}`}
        type="button"
        role="option"
        aria-selected={active}
        data-testid={
          option.create
            ? 'editor-autocomplete-create-page'
            : `editor-autocomplete-option-${option.id}`
        }
        style={style}
        className={[
          'editor-autocomplete__item',
          active ? 'editor-autocomplete__item--active' : '',
          option.create ? 'editor-autocomplete__item--create' : '',
          isHeading ? 'editor-autocomplete__item--heading' : '',
        ]
          .filter(Boolean)
          .join(' ')}
        onMouseMove={() => {
          if (pointerMoved()) onHighlight(index);
        }}
        onMouseDown={(e) => {
          // Keep focus on the block editor input while applying completion
          e.preventDefault();
          handledMouseDownIdRef.current = option.id;
          onSelect(option);
        }}
        onClick={(e) => {
          if (handledMouseDownIdRef.current === option.id) {
            handledMouseDownIdRef.current = null;
            return;
          }
          e.preventDefault();
          onSelect(option);
        }}
      >
        <span className="editor-autocomplete__main">
          <span className="editor-autocomplete__icon">{iconForOption(option)}</span>
          <span className="editor-autocomplete__text">
            <span className="editor-autocomplete__label">{option.label}</span>
            {option.preview ? (
              <span className="editor-autocomplete__preview">
                {renderPreviewWithMatch(option.preview, trigger.query)}
              </span>
            ) : option.description ? (
              <span className="editor-autocomplete__desc">{option.description}</span>
            ) : null}
          </span>
        </span>
        {option.hint ? <span className="editor-autocomplete__hint">{option.hint}</span> : null}
        {option.badge ? (
          <span className="editor-autocomplete__badge voice-meta">{option.badge}</span>
        ) : null}
      </button>
    );
  };

  // Partition options preserving exact flat indices for keyboard navigation
  const groupedSections = (() => {
    if (!hasGroups) return null;
    const sections: Array<{
      group: string | null;
      label: string;
      items: Array<{ option: AutocompleteOption; index: number }>;
    }> = [];
    options.forEach((option, index) => {
      const grp = option.group ?? null;
      const last = sections[sections.length - 1];
      if (last && last.group === grp) {
        last.items.push({ option, index });
      } else {
        sections.push({
          group: grp,
          label: option.groupLabel ?? grp ?? '',
          items: [{ option, index }],
        });
      }
    });
    return sections;
  })();

  return (
    <div
      className="editor-autocomplete"
      role="listbox"
      aria-label={headerTitle}
      data-testid="editor-autocomplete"
      data-kind={trigger.kind}
    >
      <div className="editor-autocomplete__head">{headerTitle}</div>
      {options.length === 0 ? (
        <div className="editor-autocomplete__empty">{emptyMessage}</div>
      ) : groupedSections ? (
        groupedSections.map((sec, sIdx) =>
          sec.group ? (
            <div
              key={`${sec.group}-${sIdx}`}
              className="editor-autocomplete__group-wrap"
              role="group"
              aria-label={sec.label}
            >
              <div
                className="editor-autocomplete__group"
                role="presentation"
                data-testid={`editor-autocomplete-group-${sec.group}`}
              >
                {sec.label}
              </div>
              {sec.items.map(({ option, index }) => renderOption(option, index))}
            </div>
          ) : (
            <div key={`ungrouped-${sIdx}`}>
              {sec.items.map(({ option, index }) => renderOption(option, index))}
            </div>
          ),
        )
      ) : (
        options.map((option, index) => renderOption(option, index))
      )}
      {trigger.kind === 'macro' ? (
        <button
          type="button"
          className="editor-autocomplete__manage"
          data-testid="editor-autocomplete-manage"
          onMouseDown={(e) => {
            e.preventDefault();
            if (onManageMacros) {
              onManageMacros(trigger.query);
            } else {
              openMacroManager({ initialQuery: trigger.query });
            }
          }}
        >
          <SlidersHorizontal size={13} aria-hidden="true" />
          <span>{t('userMacroAcManage')}</span>
        </button>
      ) : null}
      <div className="editor-autocomplete__foot" aria-hidden="true">
        <span className="editor-autocomplete__foot-item">
          <Kbd>↑↓</Kbd> {t('autocompleteFootNavigate')}
        </span>
        <span className="editor-autocomplete__foot-item">
          <Kbd>↵</Kbd> {t('autocompleteFootAccept')}
        </span>
        <span className="editor-autocomplete__foot-item">
          <Kbd>Esc</Kbd> {t('autocompleteFootClose')}
        </span>
      </div>
    </div>
  );
}
