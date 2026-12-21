import { readdirSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const STYLES = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'styles');
const VIEWS = resolve(STYLES, 'views');

/**
 * One of the entry stylesheets (`src/styles/<name>`) with the rules that were moved out of it into
 * the lazy views' sheets (`src/styles/views/*.css`, each section marked `From <name>`) put back
 * after it — the rules as they apply once those views are open.
 */
export function readStylesheet(name: string): string {
  const parts = [readFileSync(resolve(STYLES, name), 'utf8')];
  for (const file of readdirSync(VIEWS).filter((f) => f.endsWith('.css')).sort()) {
    const text = readFileSync(resolve(VIEWS, file), 'utf8');
    const sections = text.split(/(?=\/\* From [\w-]+\.css \*\/)/);
    for (const section of sections) {
      if (section.startsWith(`/* From ${name} */`)) parts.push(section);
    }
  }
  return parts.join('\n');
}

/** Every stylesheet of src/styles as a name relative to it ('app.css', 'views/AgentsView.css'), sorted. */
export function listStylesheets(): string[] {
  const rootFiles = readdirSync(STYLES)
    .filter((f) => f.endsWith('.css'))
    .sort();
  const viewFiles = readdirSync(VIEWS)
    .filter((f) => f.endsWith('.css'))
    .sort()
    .map((f) => `views/${f}`);
  return [...rootFiles, ...viewFiles].sort();
}

/** The file itself, without the lazy views' sections readStylesheet() adds. */
export function readRawStylesheet(name: string): string {
  return readFileSync(resolve(STYLES, name), 'utf8');
}
