import { describe, expect, it } from 'vitest';
import { parseStylesheet } from '@/test/cssRules';

describe('parseStylesheet', () => {
  it('reads rules nested inside @media and @supports and collects media queries', () => {
    const css = `
      @supports (display: grid) {
        @media (max-width: 599px) {
          .pane {
            display: grid;
            min-height: var(--brulion-touch-target);
          }
        }
      }
    `;
    const parsed = parseStylesheet(css);
    expect(parsed.mediaQueries).toEqual(['@media (max-width: 599px)']);
    expect(parsed.rules).toHaveLength(1);
    expect(parsed.rules[0]!.selector).toBe('.pane');
    expect(parsed.rules[0]!.atRules).toEqual([
      '@supports (display: grid)',
      '@media (max-width: 599px)',
    ]);
    expect(parsed.rules[0]!.declarations).toEqual([
      { property: 'display', value: 'grid', important: false },
      { property: 'min-height', value: 'var(--brulion-touch-target)', important: false },
    ]);
  });

  it('keeps quoted strings and url() values with braces and semicolons as one declaration', () => {
    const css = `
      .icon::before {
        content: "};{";
        background-image: url(data:image/svg+xml;utf8,<svg></svg>);
        font-size: 14px;
      }
    `;
    const parsed = parseStylesheet(css);
    expect(parsed.rules).toHaveLength(1);
    expect(parsed.rules[0]!.declarations).toEqual([
      { property: 'content', value: '"};{"', important: false },
      {
        property: 'background-image',
        value: 'url(data:image/svg+xml;utf8,<svg></svg>)',
        important: false,
      },
      { property: 'font-size', value: '14px', important: false },
    ]);
  });

  it('ignores comments containing braces and leaves out @keyframes rules', () => {
    const css = `
      /* comment with } and { and ; */
      @keyframes pulse {
        0% { opacity: 0.4; }
        100% { opacity: 1; }
      }
      .row {
        min-height: 44px !important;
      }
    `;
    const parsed = parseStylesheet(css);
    expect(parsed.rules).toHaveLength(1);
    expect(parsed.rules[0]!.selector).toBe('.row');
    expect(parsed.rules[0]!.declarations).toEqual([
      { property: 'min-height', value: '44px', important: true },
    ]);
  });

  it('collapses multi-line selector lists and preserves Polish letters', () => {
    const css = `
      .zażółć-gęślą,
      .jaźń-wiersz {
        z-index: var(--brulion-z-popover);
      }
    `;
    const parsed = parseStylesheet(css);
    expect(parsed.rules).toHaveLength(1);
    expect(parsed.rules[0]!.selector).toBe('.zażółć-gęślą, .jaźń-wiersz');
    expect(parsed.rules[0]!.declarations).toEqual([
      { property: 'z-index', value: 'var(--brulion-z-popover)', important: false },
    ]);
  });

  it('throws on unbalanced braces and nested style rules', () => {
    expect(() => parseStylesheet('.a { color: inherit;')).toThrow(/unbalanced/i);
    expect(() => parseStylesheet('.a { color: inherit; }}')).toThrow(/unbalanced/i);
    expect(() => parseStylesheet('.parent { .child { z-index: 2; } }')).toThrow(
      /CSS nesting is not supported/i,
    );
  });
});
