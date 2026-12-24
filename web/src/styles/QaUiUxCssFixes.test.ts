import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { readStylesheet } from '@/test/stylesheets';

const STYLES_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(STYLES_DIR, '../../..');

const css = (name: string) => readStylesheet(name);

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/** Concatenates declarations from all rules matching `selector` verbatim. */
function rulesFor(source: string, selector: string): string {
  const plain = stripComments(source);
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const matches = [...plain.matchAll(new RegExp(`(?:^|\\}|\\{)\\s*${escaped}\\s*\\{([^}]*)\\}`, 'g'))];
  expect(matches.length, `expected CSS rule for ${selector}`).toBeGreaterThan(0);
  return matches.map((m) => m[1]!).join('\n');
}

describe('QA UI/UX CSS & Harness Regression Suite', () => {
  it('P1-5: wraps vertical split pane header/actions and adds ellipsis on .page-title-input', () => {
    const app = css('app.css');
    const bar = rulesFor(app, '.split-pane-bar');
    expect(bar).toMatch(/flex-wrap:\s*wrap/);
    expect(bar).toMatch(/min-width:\s*0/);

    const actions = rulesFor(app, '.split-pane-bar__actions');
    expect(actions).toMatch(/flex-wrap:\s*wrap/);
    expect(actions).toMatch(/max-width:\s*100%/);

    const title = rulesFor(app, '.split-pane-bar__label,\n.split-pane-bar__title');
    expect(title).toMatch(/min-width:\s*0/);
    expect(title).toMatch(/overflow:\s*hidden/);
    expect(title).toMatch(/text-overflow:\s*ellipsis/);

    const pageTitle = rulesFor(app, '.page-title-input');
    expect(pageTitle).toMatch(/min-width:\s*0/);
    expect(pageTitle).toMatch(/text-overflow:\s*ellipsis/);
  });

  it('scrolls the lock screen in a window lower than its card (quick capture) instead of cutting it', () => {
    const app = css('app.css');
    const overlay = rulesFor(app, '.lock-overlay');
    expect(overlay).toMatch(/overflow:\s*auto/);
    // Centred by these, a card too high for the window loses its top beyond the scroll's reach.
    expect(overlay).not.toMatch(/align-items|justify-content/);
    expect(rulesFor(app, '.lock-card')).toMatch(/margin:\s*auto/);
  });

  it('P1-6: widens desktop framed margin gutter to fit PL/EN/DE labels without left-edge clipping', () => {
    const app = css('app.css');
    const blockRow = rulesFor(app, '.block-row,\n.block-append-row');
    expect(blockRow).toMatch(/grid-template-columns:\s*108px\s+minmax\(0,\s*1fr\)/);

    const marginLabel = rulesFor(app, '.margin-label');
    expect(marginLabel).toMatch(/white-space:\s*normal/);
    expect(marginLabel).toMatch(/text-align:\s*right/);
    expect(marginLabel).toMatch(/min-width:\s*0/);

    const eo = css('editor-outliner.css');
    expect(rulesFor(eo, '.block-list')).toMatch(/--eo-gutter:\s*108px/);
  });

  it('P1-7: keeps .shell-statusbar single-line without wrapping or vertical clipping', () => {
    const app = css('app.css');
    const bar = rulesFor(app, '.shell-statusbar');
    expect(bar).toMatch(/flex-wrap:\s*nowrap/);
    expect(bar).toMatch(/overflow:\s*hidden/);

    const group = rulesFor(app, '.shell-statusbar__group');
    expect(group).toMatch(/flex-wrap:\s*nowrap/);
    expect(group).toMatch(/overflow:\s*hidden/);

    const item = rulesFor(app, '.shell-statusbar__item');
    expect(item).toMatch(/white-space:\s*nowrap/);
    expect(item).toMatch(/flex-shrink:\s*0/);

    const metric = rulesFor(app, '.shell-statusbar__metric');
    expect(metric).toMatch(/white-space:\s*nowrap/);
    expect(metric).toMatch(/text-overflow:\s*ellipsis/);
  });

  it('P1-8: gives inputs, selects, textareas, and secondary buttons clear boundaries inside .integration-subcard and .io-card', () => {
    for (const file of ['app.css', 'views/SettingsView.css']) {
      const sheet = stripComments(css(file));
      expect(sheet).toContain('.integration-subcard .b-field');
      expect(sheet).toContain('.io-card .b-field');
      expect(sheet).toContain('.integration-subcard select');
      expect(sheet).toContain('.io-card select');
      expect(sheet).toContain('.integration-subcard .b-btn--secondary');
      expect(sheet).toContain('.io-card .b-btn--secondary');
      expect(sheet).toContain(":root[data-theme='light'] .io-card .b-btn--secondary");
    }
  });

  it('P1-13: widens tablet rail to 90px, wraps labels to 2 centered lines, and prevents avatar squishing', () => {
    const app = css('app.css');
    expect(rulesFor(app, '.shell-rail-slot--tablet')).toMatch(/width:\s*90px/);
    expect(rulesFor(app, '.shell-rail--tablet')).toMatch(/width:\s*90px/);

    const tabletLabel = rulesFor(app, '.shell-rail--tablet .shell-rail__label');
    expect(tabletLabel).toMatch(/max-width:\s*100%/);
    expect(tabletLabel).toMatch(/white-space:\s*normal/);
    expect(tabletLabel).toMatch(/-webkit-line-clamp:\s*2/);
    expect(tabletLabel).toMatch(/text-align:\s*center/);

    const tabletBrand = rulesFor(app, '.shell-rail--tablet .shell-rail__brand');
    expect(tabletBrand).toMatch(/flex-direction:\s*column/);
    expect(rulesFor(app, '.shell-rail__avatar')).toMatch(/flex-shrink:\s*0/);
  });

  it('P3: wraps the log category chips instead of clipping them behind a hidden scrollbar', () => {
    const cats = rulesFor(css('views/LogsView.css'), '.logs-filters__cats');
    expect(cats).toMatch(/flex-wrap:\s*wrap/);
    expect(cats).toMatch(/min-width:\s*0/);
    // Every chip stays reachable and visible: no sideways scrolling, no fade mask, no hidden bar.
    expect(cats).not.toMatch(/overflow(-x)?:\s*(auto|scroll|hidden)/);
    expect(cats).not.toMatch(/mask-image/);
    expect(cats).not.toMatch(/scrollbar-width/);
    const sheet = stripComments(css('views/LogsView.css'));
    expect(sheet).not.toContain('.logs-filters__cats::-webkit-scrollbar');
  });

  it('P3: a low window folds the log filters behind a button instead of leaving no room for rows', () => {
    const logs = stripComments(css('views/LogsView.css'));
    expect(rulesFor(logs, '.logs-filters-toggle')).toMatch(/display:\s*none/);
    const low = logs.slice(logs.indexOf('@media (max-height: 520px)'));
    expect(low).toMatch(/\.logs-filters-toggle\s*\{\s*display:\s*inline-flex/);
    expect(low).toMatch(/\.logs-modal\[data-filters-open='false'\] \.logs-filters\s*\{\s*display:\s*none/);
    // Taller in the phone's shell only: on a desktop 10vh of backdrop and 94vh go past the window.
    expect(low).toMatch(
      /:root\[data-mobile-shell='true'\] \.b-modal--logs\s*\{\s*height:\s*min\(94vh, 760px\)/,
    );
    // One line per entry on a low window: four rows fit, the expanded entry holds the whole text.
    expect(low).toMatch(/\.logs-row__msg\s*\{[^}]*white-space:\s*nowrap[^}]*text-overflow:\s*ellipsis/);
    // A folded filter must be visible on the button.
    expect(rulesFor(logs, ".logs-filters-toggle[data-active='true']::after")).toMatch(/content:\s*''/);
  });

  it('P3: tablet rail gives a label the room of the longest word and hyphenates where it can', () => {
    const app = css('app.css');
    // The 90 px rail stays; its labels get 82 px (rail 2 px + item 2 px on each side), which holds
    // "Dokumentation" and "Einstellungen" on one line in the real app (tests/desktop).
    expect(rulesFor(app, '.shell-rail--tablet')).toMatch(/padding:\s*var\(--brulion-space-2\) 2px/);
    expect(rulesFor(app, '.shell-rail--tablet .shell-rail__item')).toMatch(/padding:\s*5px 2px/);
    // The notebook's name has the same room as the items' labels.
    expect(rulesFor(app, '.shell-rail--tablet .shell-rail__brand')).toMatch(/padding:\s*6px 2px/);
    const label = rulesFor(app, '.shell-rail--tablet .shell-rail__label');
    expect(label).toMatch(/\bhyphens:\s*auto/);
    expect(label).toMatch(/-webkit-hyphens:\s*auto/);
    // The last resort is a break inside the word, never `anywhere` / `break-all`.
    expect(label).toMatch(/overflow-wrap:\s*break-word/);
    expect(label).not.toMatch(/word-break:\s*break-all|overflow-wrap:\s*anywhere/);
  });

  it('P1-2: widens PDF sidebar to 268px, uses safe center scroll with margin-inline: auto, and fades mobile toolbar', () => {
    const parity = css('views-parity-m10a.css');
    expect(rulesFor(parity, '.pdfv-body')).toMatch(/grid-template-columns:\s*268px\s+minmax\(0,\s*1fr\)/);

    const pdf = css('views/PdfViewer.css');
    expect(rulesFor(pdf, '.pdfv-scroll')).toMatch(/align-items:\s*safe center/);
    expect(rulesFor(pdf, '.pdfv-page')).toMatch(/margin-inline:\s*auto/);
    expect(rulesFor(pdf, '.pdfv-rail .b-segmented__item')).toMatch(/padding:\s*0 6px/);
    expect(pdf).toMatch(/\.pdfv-toolbar\s*\{[^}]*mask-image:\s*linear-gradient/s);
  });

  it('P1-14: frames floating DrawingBoard dock and fixes style panel segmented control, swatches, and stylus toggles', () => {
    const ink = css('views/InkControls.css');
    const dock = rulesFor(ink, '.ink-dock');
    expect(dock).toMatch(/background:\s*var\(--brulion-bg-elevated\)/);
    expect(dock).toMatch(/box-shadow:\s*var\(--brulion-shadow-float\)/);
    expect(dock).toMatch(/border-radius:\s*var\(--brulion-radius-lg\)/);

    const panel = rulesFor(ink, '.ink-panel');
    expect(panel).toMatch(/width:\s*268px/);
    expect(rulesFor(ink, '.ink-panel__sec')).toMatch(/gap:\s*var\(--brulion-space-2\)/);
    expect(rulesFor(ink, '.ink-swatches')).toMatch(/padding:\s*4px 2px/);
    expect(rulesFor(ink, '.ink-toggle-row')).toMatch(/gap:\s*8px 12px/);
    expect(rulesFor(ink, '.ink-toggle-row')).toMatch(/flex-wrap:\s*wrap/);
  });

  it('P1-15 & P1-16: wraps QuickCapture header on mobile, widens TrayCalendarPopup, wraps tray bars, and styles checkboxes', () => {
    const desktop = css('desktop-platform.css');
    expect(rulesFor(desktop, ":root[data-mobile-shell='true'] .capture__head")).toMatch(/flex-wrap:\s*wrap/);
    expect(rulesFor(desktop, '.b-modal--tray-preview')).toMatch(/max-width:\s*420px/);
    expect(rulesFor(desktop, '.tray__capture')).toMatch(/flex-wrap:\s*wrap/);
    expect(rulesFor(desktop, '.tray__capture-input')).toMatch(/flex:\s*1 1 160px/);
    expect(rulesFor(desktop, '.tray__foot')).toMatch(/flex-wrap:\s*wrap/);
    const check = rulesFor(desktop, ".tray-check,\n.tray__task input[type='checkbox']");
    expect(check).toMatch(/appearance:\s*none/);
  });

  it('P1-17: wraps CalendarDayView task rows on phone and hides tablet calendar pill badges below 1050px', () => {
    const cal = css('views/CalendarView.css');
    expect(rulesFor(cal, ":root[data-mobile-shell='true'] .calendar-day-view__task-row")).toMatch(
      /flex-wrap:\s*wrap/,
    );

    const polish = css('views-polish.css');
    expect(polish).toMatch(/@container calendar-grid \(max-width:\s*1050px\)\s*\{[^}]*\.calendar-pill__badge\s*\{[^}]*display:\s*none/s);
    // Preserve the 563px dot-mode rule intact for designRules.test.tsx
    expect(polish).toMatch(/@container calendar-grid \(max-width:\s*563px\)/);
  });

  it('P1-18c/d: updates .b-badge to flexible UI label typography, fixes LogsView grid/filters, and prevents RemotePublishPanel overflow', () => {
    const app = css('app.css');
    const badge = rulesFor(app, '.b-badge');
    expect(badge).toMatch(/min-height:\s*18px/);
    expect(badge).toMatch(/height:\s*auto/);
    expect(badge).toMatch(/gap:\s*4px/);
    expect(badge).toMatch(/font-family:\s*var\(--brulion-font-ui\)/);
    expect(badge).toMatch(/font-size:\s*var\(--brulion-text-label\)/);

    const logs = css('views/LogsView.css');
    expect(rulesFor(logs, '.logs-filters')).toMatch(/flex-wrap:\s*wrap/);
    expect(rulesFor(logs, '.logs-row__main')).toMatch(
      /grid-template-columns:\s*76px 84px minmax\(110px,\s*max-content\)/,
    );
    expect(rulesFor(logs, ":root[data-mobile-shell='true'] .logs-filters__cats")).toMatch(
      /flex:\s*1 1 100%/,
    );

    const io = css('io-publish-qr-clipper.css');
    expect(rulesFor(io, '.io-option-row > .b-segmented,\n.publish-target-segmented')).toMatch(
      /flex-wrap:\s*wrap/,
    );
  });

  it('P1-19: aligns image embeds cleanly, removes mobile phantom toolbar gap, hides resize handles at rest, and darkens lightbox scrim', () => {
    const rich = css('rich-blocks-views.css');
    expect(rulesFor(rich, '.ofm-embed--image')).toMatch(/display:\s*block/);
    expect(rulesFor(rich, '.met-img__handle')).toMatch(/opacity:\s*0/);
    expect(rulesFor(rich, ":root[data-mobile-shell='true'] .met-img__bar")).toMatch(/display:\s*none/);

    const tokens = css('tokens.css');
    expect(tokens).toContain('--brulion-scrim-strong:');
    expect(rulesFor(css('views-polish.css'), '.ofm-lightbox')).toMatch(
      /background:\s*var\(--brulion-scrim-strong\)/,
    );
  });

  it('P1-20: defines complete token-compliant ScanView styles matching ScanView.tsx classes', () => {
    const scan = css('views/ScanView.css');
    for (const selector of [
      '.scan-stage__quad',
      '.scan-thumb__img',
      '.scan-thumb__num',
      '.scan-thumb__act',
      '.scan-thumb__act--danger',
      '.scan-thumb--add',
      '.scan-side__group',
      '.scan-side__label',
      '.scan-side__row',
      '.scan-capturebar__right',
      '.scan-dropzone__hint',
      '.scan-view__insert',
    ]) {
      expect(scan, `missing ${selector} in ScanView.css`).toContain(selector);
    }
    expect(rulesFor(scan, '.scan-stage__quad')).toMatch(/fill:\s*var\(--brulion-accent-bg\)/);
    expect(rulesFor(scan, '.scan-stage__quad')).toMatch(/stroke:\s*var\(--brulion-accent\)/);
  });

  it('P2 polish: covers form controls, light-mode contrast, mobile sheets, touch targets, and neutral icon tiles', () => {
    const app = css('app.css');
    expect(rulesFor(app, "input[type='number']")).toMatch(/appearance:\s*textfield/);
    expect(rulesFor(app, 'select:not([multiple]):disabled')).toMatch(/opacity:\s*0\.55/);
    expect(rulesFor(app, '.b-btn--primary:disabled')).toMatch(/color:\s*var\(--brulion-fg-faint\)/);
    expect(rulesFor(app, ":root[data-theme='light'] .b-kbd")).toMatch(/border-color:\s*var\(--brulion-border\)/);
    expect(rulesFor(app, '.block-append-trigger__text')).toMatch(/opacity:\s*0\.85/);
    expect(rulesFor(app, '.vault-docs-card__icon')).not.toContain('accent');
    expect(rulesFor(app, '.notif-popover--mobile')).toMatch(/bottom:\s*calc\(84px/);

    expect(rulesFor(css('views/ExtensionsView.css'), '.gym-quick-card__badge')).not.toContain('accent');
    expect(rulesFor(css('views/HabitsView.css'), ":root[data-theme='light'] .habit-heatmap__dot")).toMatch(
      /background:\s*var\(--brulion-chip-neutral-bg\)/,
    );
    expect(rulesFor(css('views/SettingsView.css'), ":root[data-mobile-shell='true'] .settings-layout--mobile .sp-surface")).toMatch(
      /flex:\s*1 1 0/,
    );
    expect(rulesFor(css('views/SettingsView.css'), '.settings-layout--mobile .settings-nav')).toMatch(
      /--mobile-pill-clearance/,
    );
    expect(rulesFor(css('views/BasesView.css'), ":root[data-mobile-shell='true'] .base-card .base-card__tabs.b-segmented")).toMatch(
      /overflow-x:\s*auto/,
    );
    expect(rulesFor(css('views-polish.css'), '.base-board__card-title')).toMatch(/text-align:\s*left/);
    expect(rulesFor(css('views-polish.css'), '.base-gallery__title')).toMatch(/text-align:\s*left/);
    expect(rulesFor(css('rich-blocks-views.css'), '.tg-snippet__tag')).toMatch(/white-space:\s*nowrap/);
    expect(rulesFor(css('automation-macros-plugins.css'), '.m9b-ext-settings__body')).toMatch(
      /padding:\s*var\(--brulion-space-3\)/,
    );

    const mobile = css('android-mobile.css');
    expect(rulesFor(mobile, '.mobile-inspector-drawer .shell-inspector__tabs .b-segmented__item')).toMatch(
      /min-height:\s*var\(--brulion-touch-target\)/,
    );
    expect(rulesFor(mobile, '.page-mobile-menu__mode .b-segmented')).toMatch(
      /grid-template-columns:\s*repeat\(2,\s*1fr\)/,
    );
    expect(rulesFor(mobile, ":root[data-mobile-shell='true'] .b-modal-backdrop")).toMatch(
      /safe-area-inset-left/,
    );
    expect(mobile).toMatch(/@media \(max-width:\s*600px\)[\s\S]*\.irb__fold::after[\s\S]*\.irb__edit::after/);

    const androidPlatform = css('android-platform.css');
    expect(rulesFor(androidPlatform, '.as-sheet')).toMatch(/var\(--brulion-ime-bottom/);
    expect(rulesFor(androidPlatform, ":root[data-mobile-shell='true'] .sa-stack .sheet-row > .b-segmented")).toMatch(
      /overflow-x:\s*auto/,
    );

    const sp = css('settings-parity.css');
    expect(rulesFor(sp, ":root[data-mobile-shell='true'] .settings-layout--mobile .sp-ext__actions .b-btn")).toMatch(
      /white-space:\s*nowrap/,
    );
  });

  it('breaks a long name in the question about unsaved work instead of cutting it', () => {
    expect(
      rulesFor(css('automation-macros-plugins.css'), '.m9b-question .m9b-dialog-body'),
    ).toMatch(/overflow-wrap:\s*anywhere/);
  });

  it('QA Harness: initializes matrix current.theme to null, waits past 320ms theme veil, and seeds templates/Spotkanie QA.md', () => {
    const desktopSweep = readFileSync(resolve(REPO_ROOT, 'tests/desktop/lib/sweep.mjs'), 'utf8');
    expect(desktopSweep).toMatch(/const current = \{\s*theme:\s*null,/);
    expect(desktopSweep).toMatch(/await sleep\(400\)/);

    const androidSweep = readFileSync(resolve(REPO_ROOT, 'tests/android/lib/sweep.mjs'), 'utf8');
    expect(androidSweep).toMatch(/const current = \{\s*theme:\s*null,/);
    expect(androidSweep).toMatch(/await sleep\(400\)/);

    const qaVault = readFileSync(resolve(REPO_ROOT, 'tests/android/lib/qa-vault.mjs'), 'utf8');
    expect(qaVault).toContain("relPath: 'templates/Spotkanie QA.md'");
    expect(qaVault).toContain("folderId: 'templates'");
  });
});
