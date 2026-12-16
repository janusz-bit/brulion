import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ChatDrawingPreview, sanitizeSvgMarkup } from './ChatRichCards';

const SVG_NS = 'http://www.w3.org/2000/svg';
const DANGEROUS = 'img,iframe,script,[onerror],[onload]';

const PAYLOADS: Record<string, string> = {
  'processing instruction with <img onerror>': `<svg xmlns="${SVG_NS}"><?x > <img src=x onerror=alert(1)>?></svg>`,
  'processing instruction with <iframe>': `<svg xmlns="${SVG_NS}"><?x > <iframe src="https://evil.example">?> </svg>`,
  'processing instruction nested in <g>': `<svg xmlns="${SVG_NS}"><g><rect width="5" height="5"/><?x > <img src=x onerror=alert(1)>?></g></svg>`,
  'XML comment': `<svg xmlns="${SVG_NS}"><!-- --><img src=x onerror=alert(1)> --><circle r="3"/></svg>`,
  'XML comment closed early by HTML': `<svg xmlns="${SVG_NS}"><g><!--> <img src=x onerror=alert(1)> --></g></svg>`,
  'CDATA section at the root': `<svg xmlns="${SVG_NS}"><![CDATA[<img src=x onerror=alert(1)>]]></svg>`,
  'CDATA section inside <text>': `<svg xmlns="${SVG_NS}"><text x="1" y="9"><![CDATA[</text><iframe src="https://evil.example"></iframe><img src=x onerror=alert(1)>]]></text></svg>`,
};

const POLISH = `<svg xmlns="${SVG_NS}" viewBox="0 0 100 40"><text x="4" y="20">Zażółć gęślą jaźń ąćęłńóśźż</text></svg>`;

/** Parses the sanitizer's output the way `dangerouslySetInnerHTML` would: as HTML. */
function parseAsHtml(markup: string): HTMLElement {
  const host = document.createElement('div');
  host.innerHTML = markup;
  return host;
}

describe('sanitizeSvgMarkup', () => {
  for (const [name, payload] of Object.entries(PAYLOADS)) {
    it(`never lets HTML out of the SVG through a ${name}`, () => {
      const clean = sanitizeSvgMarkup(payload);
      expect(clean).not.toContain('<?');
      expect(clean).not.toContain('<!--');
      expect(clean).not.toContain('<![CDATA[');
      expect(clean).not.toMatch(/<(img|iframe|script)\b/i);
      expect(parseAsHtml(clean).querySelector(DANGEROUS)).toBeNull();
    });
  }

  it('keeps CDATA text as escaped text inside <text>', () => {
    const clean = sanitizeSvgMarkup(
      `<svg xmlns="${SVG_NS}"><text><![CDATA[a < b & c]]></text></svg>`,
    );
    const text = parseAsHtml(clean).querySelector('text');
    expect(text?.textContent).toBe('a < b & c');
  });

  it('keeps a valid Polish drawing intact', () => {
    const clean = sanitizeSvgMarkup(POLISH);
    expect(clean).toContain('Zażółć gęślą jaźń ąćęłńóśźż');
    expect(clean).toContain('viewBox="0 0 100 40"');
    const text = parseAsHtml(clean).querySelector('text');
    expect(text?.textContent).toBe('Zażółć gęślą jaźń ąćęłńóśźż');
  });
});

describe('ChatDrawingPreview', () => {
  for (const [name, payload] of Object.entries(PAYLOADS)) {
    it(`renders no live HTML from a ${name}`, () => {
      const { container } = render(
        <ChatDrawingPreview drawing={{ id: 'd1', title: 'Rysunek', svg: payload, caption: '' }} />,
      );
      expect(container.querySelector(DANGEROUS)).toBeNull();
      expect(container.innerHTML).not.toContain('<?');
      expect(container.innerHTML).not.toContain('<!--');
    });
  }

  it('renders a valid Polish drawing as real SVG', () => {
    const { container, getByTestId } = render(
      <ChatDrawingPreview drawing={{ id: 'd2', title: 'Rysunek', svg: POLISH, caption: '' }} />,
    );
    const svg = getByTestId('chat-drawing-open').querySelector('svg');
    expect(svg).not.toBeNull();
    expect(svg?.namespaceURI).toBe(SVG_NS);
    expect(svg?.getAttribute('viewBox')).toBe('0 0 100 40');
    const text = svg?.querySelector('text');
    expect(text?.namespaceURI).toBe(SVG_NS);
    expect(text?.textContent).toBe('Zażółć gęślą jaźń ąćęłńóśźż');
    expect(container.querySelector(DANGEROUS)).toBeNull();
  });

  it('puts an SVG without xmlns into the SVG namespace', () => {
    const { getByTestId } = render(
      <ChatDrawingPreview
        drawing={{
          id: 'd3',
          title: 'Rysunek',
          svg: '<svg viewBox="0 0 10 10"><circle r="3" stroke-width="2"/></svg>',
          caption: '',
        }}
      />,
    );
    const circle = getByTestId('chat-drawing-open').querySelector('circle');
    expect(circle?.namespaceURI).toBe(SVG_NS);
    expect(circle?.getAttribute('stroke-width')).toBe('2');
  });
});
