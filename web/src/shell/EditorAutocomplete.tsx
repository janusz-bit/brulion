import {
  Calendar,
  CheckSquare,
  Code2,
  FileText,
  Hash,
  Heading2,
  MessageSquareQuote,
  Minus,
  Puzzle,
} from 'lucide-react';
import type { ReactNode } from 'react';
import type { TranslationKey } from '@/i18n/pl';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionSummary, TagEntry, TreePageRef } from '@/rpc';
import { fuzzyScore } from './fuzzy';

export type AutocompleteKind = 'wikilink' | 'tag' | 'slash';

export interface AutocompleteTrigger {
  kind: AutocompleteKind;
  query: string;
  start: number;
  end: number;
}

export type SlashActionKind =
  | 'todo'
  | 'heading1'
  | 'heading'
  | 'heading3'
  | 'code'
  | 'calc'
  | 'dataview'
  | 'mermaid'
  | 'chart'
  | 'callout'
  | 'today'
  | 'date-picker'
  | 'drawing'
  | 'separator'
  | 'extension';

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
}

/**
 * Inspects the block text up to the cursor offset and returns an active autocomplete trigger
 * for `[[` (wikilinks), `#` (tags), or `/` (slash commands at start of block or after space).
 */
export function detectAutocompleteTrigger(text: string, caret: number): AutocompleteTrigger | null {
  const safeCaret = Math.max(0, Math.min(text.length, caret));
  const before = text.slice(0, safeCaret);

  const wikiMatch = /\[\[([^\]\n]*)$/.exec(before);
  if (wikiMatch) {
    return {
      kind: 'wikilink',
      query: wikiMatch[1] ?? '',
      start: wikiMatch.index,
      end: safeCaret,
    };
  }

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
}

export function buildAutocompleteOptions({
  trigger,
  pages,
  tags,
  extensions,
  todayDate,
  t,
}: BuildAutocompleteOptionsInput): AutocompleteOption[] {
  const query = trigger.query.trim();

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

    return scored.slice(0, 8).map((page) => ({
      id: `wiki-${page.id}`,
      label: page.title,
      description: page.folderName,
      kind: 'wikilink',
      insertText: `[[${page.title}]]`,
    }));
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

  // Slash commands
  const builtIn: Array<AutocompleteOption & { keywords: string[] }> = [
    {
      id: 'slash-todo',
      label: t('slashTodoTitle'),
      description: t('slashTodoDesc'),
      badge: 'TODO',
      kind: 'slash',
      action: 'todo',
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
      keywords: ['h3', 'heading3', 'podtytul', 'naglowek 3', 'uberschrift 3'],
    },
    {
      id: 'slash-date-picker',
      label: t('slashDatePickerTitle'),
      description: t('slashDatePickerDesc'),
      badge: '⏰',
      kind: 'slash',
      action: 'date-picker',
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
      id: 'slash-drawing',
      label: t('slashDrawingTitle'),
      description: t('slashDrawingDesc'),
      badge: 'SVG',
      kind: 'slash',
      action: 'drawing',
      keywords: ['draw', 'drawing', 'svg', 'sketch', 'rysunek', 'szkic', 'zeichnung', 'excalidraw'],
    },
    {
      id: 'slash-code',
      label: t('slashCodeTitle'),
      description: t('slashCodeDesc'),
      badge: '```',
      kind: 'slash',
      action: 'code',
      insertText: '```\n\n```',
      keywords: ['code', 'kod', 'fence', 'snippet', 'blok'],
    },
    {
      id: 'slash-calc',
      label: t('slashCalcTitle'),
      description: t('slashCalcDesc'),
      badge: 'calc',
      kind: 'slash',
      action: 'calc',
      insertText: '```calc\n\n```',
      keywords: ['calc', 'kalkulator', 'math', 'rechner', 'formula'],
    },
    {
      id: 'slash-dataview',
      label: t('slashDataviewTitle'),
      description: t('slashDataviewDesc'),
      badge: 'TABLE',
      kind: 'slash',
      action: 'dataview',
      insertText: '```dataview\nTABLE status\nFROM #brulion\n```',
      keywords: ['dataview', 'table', 'tabela', 'tabelle', 'query'],
    },
    {
      id: 'slash-mermaid',
      label: t('slashMermaidTitle'),
      description: t('slashMermaidDesc'),
      badge: 'diagram',
      kind: 'slash',
      action: 'mermaid',
      insertText: '```mermaid\nflowchart TD\n  A --> B\n```',
      keywords: ['mermaid', 'diagram', 'flowchart', 'schemat'],
    },
    {
      id: 'slash-chart',
      label: t('slashChartTitle'),
      description: t('slashChartDesc'),
      badge: 'chart',
      kind: 'slash',
      action: 'chart',
      insertText: '```chart\ntype: bar\nlabels: [A, B, C]\nvalues: [1, 2, 3]\n```',
      keywords: ['chart', 'wykres', 'diagramm', 'bar', 'line'],
    },
    {
      id: 'slash-callout',
      label: t('slashCalloutTitle'),
      description: t('slashCalloutDesc'),
      badge: 'NOTE',
      kind: 'slash',
      action: 'callout',
      insertText: '> [!NOTE] ',
      keywords: ['callout', 'note', 'ramka', 'uwaga', 'hinweis'],
    },
    {
      id: 'slash-today',
      label: t('slashTodayTitle'),
      description: t('slashTodayDesc'),
      badge: todayDate,
      kind: 'slash',
      action: 'today',
      insertText: todayDate,
      keywords: ['today', 'dzis', 'date', 'data', 'heute', 'datum'],
    },
    {
      id: 'slash-separator',
      label: t('slashSeparatorTitle'),
      description: t('slashSeparatorDesc'),
      badge: '---',
      kind: 'slash',
      action: 'separator',
      insertText: '---',
      keywords: ['separator', 'divider', 'hr', 'linia', 'trennlinie'],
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
        keywords: [ext.name, cmd.title, 'extension', 'rozszerzenie', 'erweiterung'],
      })),
    );

  const all = [...builtIn, ...extCommands];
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

  return filtered.slice(0, 14);
}

export interface EditorAutocompleteProps {
  trigger: AutocompleteTrigger;
  options: AutocompleteOption[];
  selectedIndex: number;
  onHighlight: (index: number) => void;
  onSelect: (option: AutocompleteOption) => void;
}

function iconForOption(option: AutocompleteOption): ReactNode {
  if (option.kind === 'wikilink') return <FileText size={14} />;
  if (option.kind === 'tag') return <Hash size={14} />;
  switch (option.action) {
    case 'todo':
      return <CheckSquare size={14} />;
    case 'heading':
      return <Heading2 size={14} />;
    case 'code':
      return <Code2 size={14} />;
    case 'callout':
      return <MessageSquareQuote size={14} />;
    case 'today':
      return <Calendar size={14} />;
    case 'separator':
      return <Minus size={14} />;
    case 'extension':
      return <Puzzle size={14} />;
    default:
      return <FileText size={14} />;
  }
}

export function EditorAutocomplete({
  trigger,
  options,
  selectedIndex,
  onHighlight,
  onSelect,
}: EditorAutocompleteProps) {
  const { t } = useI18n();

  const headerTitle =
    trigger.kind === 'wikilink'
      ? t('autocompletePagesTitle')
      : trigger.kind === 'tag'
        ? t('autocompleteTagsTitle')
        : t('autocompleteSlashTitle');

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
        <div className="editor-autocomplete__empty">{t('autocompleteEmpty')}</div>
      ) : (
        options.map((option, index) => {
          const active = index === selectedIndex;
          return (
            <button
              key={option.id}
              type="button"
              role="option"
              aria-selected={active}
              className={`editor-autocomplete__item ${active ? 'editor-autocomplete__item--active' : ''}`.trim()}
              onMouseEnter={() => onHighlight(index)}
              onMouseDown={(e) => {
                // Keep focus on the block editor input while applying completion
                e.preventDefault();
                onSelect(option);
              }}
            >
              <span className="editor-autocomplete__main">
                <span className="editor-autocomplete__icon">{iconForOption(option)}</span>
                <span className="editor-autocomplete__text">
                  <span className="editor-autocomplete__label">{option.label}</span>
                  {option.description ? (
                    <span className="editor-autocomplete__desc">{option.description}</span>
                  ) : null}
                </span>
              </span>
              {option.badge ? (
                <span className="editor-autocomplete__badge voice-meta">{option.badge}</span>
              ) : null}
            </button>
          );
        })
      )}
    </div>
  );
}
