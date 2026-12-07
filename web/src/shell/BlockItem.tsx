import { Check, ChevronDown, ChevronRight } from 'lucide-react';
import type { CSSProperties, ReactNode } from 'react';
import { Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { EditorBlock, MarginTick } from '@/rpc';

export interface BlockItemProps {
  block: EditorBlock;
  onToggleTask?: (blockId: string) => void;
  onToggleFold?: (blockId: string) => void;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onClickTick?: (tick: MarginTick) => void;
}

function renderInlineText(
  text: string,
  onOpenLink?: (title: string) => void,
  onClickTag?: (tag: string) => void,
): ReactNode {
  const tokenRegex = /(\[\[[^\]]+\]\]|`[^`]+`|#[\p{L}\p{N}_/-]+)/gu;
  const parts: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null = tokenRegex.exec(text);

  while (match !== null) {
    if (match.index > lastIndex) {
      parts.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    if (token.startsWith('[[') && token.endsWith(']]')) {
      const target = token.slice(2, -2);
      parts.push(
        <button
          key={`${match.index}-${target}`}
          type="button"
          className="inline-link"
          onClick={() => onOpenLink?.(target)}
        >
          {target}
        </button>,
      );
    } else if (token.startsWith('`') && token.endsWith('`')) {
      parts.push(
        <code key={`${match.index}-code`} className="inline-code">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith('#')) {
      const tag = token.slice(1);
      parts.push(
        <button
          key={`${match.index}-${tag}`}
          type="button"
          className="inline-tag"
          onClick={() => onClickTag?.(tag)}
        >
          {token}
        </button>,
      );
    }
    lastIndex = tokenRegex.lastIndex;
    match = tokenRegex.exec(text);
  }

  if (lastIndex < text.length) {
    parts.push(text.slice(lastIndex));
  }
  return parts;
}

export function BlockItem({
  block,
  onToggleTask,
  onToggleFold,
  onOpenLink,
  onClickTag,
  onClickTick,
}: BlockItemProps) {
  const { t } = useI18n();
  const headingMatch = /^(#{1,3})\s+(.+)$/.exec(block.text);
  const indentStyle = { '--indent': block.indent } as CSSProperties;
  const primaryTick = block.ticks?.[0];

  const isNumericLabel = (label: string) => /^[−\-+]?\d/.test(label);

  return (
    <div className="block-row" data-block-id={block.id}>
      <div className="margin-gutter">
        {primaryTick ? (
          <button
            type="button"
            className="margin-tick-btn"
            title={primaryTick.description}
            aria-label={primaryTick.description}
            onClick={() => onClickTick?.(primaryTick)}
          >
            <span
              className={`margin-label ${isNumericLabel(primaryTick.label) ? 'voice-meta' : ''}`.trim()}
            >
              {primaryTick.kind === 'edit' ? t('marginEditing') : primaryTick.label}
            </span>
            {primaryTick.kind === 'edit' ? (
              <span className="margin-dot-edit" aria-hidden="true" />
            ) : (
              <span className={`margin-tick margin-tick--${primaryTick.kind}`} aria-hidden="true" />
            )}
          </button>
        ) : null}
      </div>

      <div
        className={`block-body ${block.indent > 0 ? 'block-body--indented' : ''}`.trim()}
        style={indentStyle}
      >
        {block.hasChildren ? (
          <button
            type="button"
            className="block-fold-btn"
            aria-expanded={!block.collapsed}
            aria-label={block.collapsed ? t('expandBlock') : t('collapseBlock')}
            title={block.collapsed ? t('expandBlock') : t('collapseBlock')}
            onClick={() => onToggleFold?.(block.id)}
          >
            {block.collapsed ? (
              <ChevronRight size={16} strokeWidth={2} />
            ) : (
              <ChevronDown size={16} strokeWidth={2} />
            )}
          </button>
        ) : null}

        {block.isTask ? (
          <button
            type="button"
            className="task-check-btn"
            role="checkbox"
            aria-checked={Boolean(block.done)}
            aria-label={block.text}
            onClick={() => onToggleTask?.(block.id)}
          >
            <span className={`task-box ${block.done ? 'task-box--done' : ''}`.trim()}>
              {block.done ? <Check size={12} strokeWidth={2.5} /> : null}
            </span>
          </button>
        ) : !headingMatch ? (
          <span
            className={`block-bullet ${block.hasChildren ? 'block-bullet--station' : ''}`.trim()}
            aria-hidden="true"
          />
        ) : null}

        <div className={`block-content ${block.done ? 'block-content--done' : ''}`.trim()}>
          {headingMatch ? (
            <h3 className="block-heading">{headingMatch[2]}</h3>
          ) : (
            <>
              <span>{renderInlineText(block.text, onOpenLink, onClickTag)}</span>
              {block.reminder ? (
                <>
                  {' '}
                  <Chip kind="reminder">{block.reminder}</Chip>
                </>
              ) : null}
              {block.overdue && block.due ? (
                <>
                  {' '}
                  <Chip kind="overdue">{block.due}</Chip>
                </>
              ) : null}
              {block.collapsed && (block.hiddenCount ?? 0) > 0 ? (
                <>
                  {' '}
                  <Chip
                    kind="neutral"
                    onClick={() => onToggleFold?.(block.id)}
                    title={t('expandBlock')}
                  >
                    {t('hiddenBlocks', { count: block.hiddenCount ?? 0 })}
                  </Chip>
                </>
              ) : null}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
