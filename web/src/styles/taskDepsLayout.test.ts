import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), 'editor-outliner.css'), 'utf8')
  .replace(/\/\*[\s\S]*?\*\//g, '');

/** The declarations of every rule whose selector list holds `selector`, joined. */
function rule(selector: string): string {
  const found: string[] = [];
  for (const match of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selectors = match[1]!.split(',').map((one) => one.trim());
    if (selectors.includes(selector)) found.push(match[2]!);
  }
  if (found.length === 0) throw new Error(`no rule for ${selector}`);
  return found.join('\n');
}

describe('the task dependency dialog keeps its footer in the window', () => {
  it('makes the wrapper between the modal and its three parts a shrinking flex column', () => {
    const wrapper = rule('.task-deps');
    expect(wrapper).toMatch(/display:\s*flex;/);
    expect(wrapper).toMatch(/flex-direction:\s*column;/);
    // `min-height: 0` lets the column be shorter than its content, so the body can scroll.
    expect(wrapper).toMatch(/min-height:\s*0;/);
  });

  it('scrolls the body, never the footer', () => {
    const body = rule('.task-deps__body');
    expect(body).toMatch(/overflow-y:\s*auto;/);
    expect(body).toMatch(/min-height:\s*0;/);
    expect(rule('.task-deps__footer')).toMatch(/flex:\s*none;/);
  });

  it('caps the modal at the window and keeps the list of results from outgrowing a low window', () => {
    expect(rule('.b-modal--task-deps')).toMatch(/max-height:\s*82vh;/);
    expect(rule('.task-deps__results')).toMatch(/max-height:\s*min\(280px, 36vh\);/);
  });
});
