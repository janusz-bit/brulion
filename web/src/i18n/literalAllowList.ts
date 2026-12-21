/** A user-visible literal that is not language, with the reason it may stay in a component. */
export interface LiteralAllowEntry {
  /** Path under `web/src`, with `/`. */
  file: string;
  /** The exact text of the literal (never a line number: lines move). */
  text: string;
  reason: string;
}

const BRAND = 'A product or service name: written the same in every language';
const UNIT = 'A unit symbol: the same in every language';
const GLYPH = 'A glyph standing for a function, not a word';
const CODE = 'Code, a file name or a format the user types or reads as it is written';
const EXAMPLE = 'An example value of a field (a path, a template or a list), not a sentence';

/**
 * Reviewed exceptions of `hardcodedLiterals.test.ts`. Keyboard shortcuts, URLs and e-mail
 * addresses are exempt by pattern in the test and are not listed here.
 */
export const LITERAL_ALLOW_LIST: readonly LiteralAllowEntry[] = [
  { file: 'components/gallery/ComponentGallery.tsx', text: ' · sm', reason: CODE + ' (Button size="sm" prop value in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'icon · ', reason: CODE + ' (Button variant="icon" prop value in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'onClick · ', reason: CODE + ' (Chip onClick prop name in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'tablist', reason: CODE + ' (SegmentedControl ARIA role="tablist" in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'radiogroup · block', reason: CODE + ' (SegmentedControl role="radiogroup" and block prop in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'label', reason: CODE + ' (Switch/Spinner label prop name in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'editor', reason: CODE + ' (Menu look="editor" prop value in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: 'action', reason: CODE + ' (EmptyState action prop name in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: '14 px', reason: UNIT + ' (Spinner size in pixels in the component gallery)' },
  { file: 'components/gallery/ComponentGallery.tsx', text: '20 px', reason: UNIT + ' (Spinner size in pixels in the component gallery)' },
  { file: 'shell/BootFrame.tsx', text: 'Brulion', reason: BRAND },
  { file: 'views/IntroView.tsx', text: 'Brulion', reason: BRAND },
  { file: 'shell/FindBar.tsx', text: 'Aa', reason: 'The glyph of the case-sensitive search switch, as in every editor' },
  { file: 'views/SearchView.tsx', text: 'Aa', reason: 'The glyph of the case-sensitive search switch, as in every editor' },
  { file: 'views/SettingsM7Dialogs.tsx', text: 'Aa', reason: 'The glyph of the case-sensitive search switch, as in every editor' },
  { file: 'shell/InlineMarkdown.tsx', text: 'px', reason: UNIT },
  { file: 'shell/InteractiveTableBlock.tsx', text: 'fx', reason: GLYPH + ' (the formula bar, as in a spreadsheet)' },
  { file: 'shell/ObsidianSettingsPanels.tsx', text: 'my-snippet.css', reason: CODE },
  { file: 'shell/ObsidianSettingsPanels.tsx', text: '.reading-heading--h1 { letter-spacing: 0.02em; }', reason: CODE },
  { file: 'shell/OfmBlocks.tsx', text: 'text', reason: 'The name of the code fence language of a block that has none: a code identifier' },
  { file: 'shell/RichPageBlocks.tsx', text: 'calc', reason: 'The fence language of the block, as the user wrote it in Markdown (docs/SYNTAX.md)' },
  { file: 'shell/RichPageBlocks.tsx', text: 'mermaid', reason: 'The fence language of the block, as the user wrote it in Markdown (docs/SYNTAX.md)' },
  { file: 'shell/RichPageBlocks.tsx', text: 'chart', reason: 'The fence language of the block, as the user wrote it in Markdown (docs/SYNTAX.md)' },
  { file: 'shell/RichPageBlocks.tsx', text: 'ERR', reason: 'The error code of a failed calculation, like "#N/A" in a spreadsheet: the same in every language' },
  { file: 'shell/SlashMenu.tsx', text: 'YouTube', reason: BRAND },
  { file: 'shell/SlashMenu.tsx', text: 'YouTube Shorts', reason: BRAND },
  { file: 'shell/YouTubeEmbedCard.tsx', text: 'Shorts', reason: BRAND },
  { file: 'shell/YouTubeEmbedCard.tsx', text: 'youtube.com ·', reason: 'The domain of the embedded video' },
  { file: 'shell/XPostEmbedCard.tsx', text: 'x.com', reason: 'The domain of the embedded post' },
  { file: 'shell/StatusBar.tsx', text: 'VIM', reason: 'The name of the editing mode (Vim), written as the editor writes it' },
  { file: 'shell/StatusBar.tsx', text: 'VIM ', reason: 'The name of the editing mode (Vim), written as the editor writes it' },
  { file: 'views/PageView.tsx', text: 'VIM ·', reason: 'The name of the editing mode (Vim), written as the editor writes it' },
  { file: 'views/AttachmentsView.tsx', text: 'PL', reason: 'An ISO language code in the list of recognition languages: the same in every UI language' },
  { file: 'views/AttachmentsView.tsx', text: 'EN', reason: 'An ISO language code in the list of recognition languages: the same in every UI language' },
  { file: 'views/AttachmentsView.tsx', text: 'DE', reason: 'An ISO language code in the list of recognition languages: the same in every UI language' },
  {
    file: 'views/BackupsView.tsx',
    text: 'YAML: tag → tags, alias → aliases, cssclass → cssclasses',
    reason: 'A literal rewrite rule shown as the Obsidian-compatible keys it renames: code, not a sentence',
  },
  { file: 'views/BackupsView.tsx', text: 'Markdown [text](note.md) → [[note|text]]', reason: CODE },
  { file: 'views/BackupsView.tsx', text: 'Wikilinks [[note]] → [note](note.md)', reason: CODE },
  { file: 'views/BasesView.tsx', text: 'YAML', reason: 'The name of a file format' },
  { file: 'views/CalendarEventDialog.tsx', text: 'CalDAV', reason: 'The name of a protocol' },
  { file: 'views/CodeView.tsx', text: 'HEAD', reason: 'The git name of the checked-out commit when no branch is checked out' },
  { file: 'views/m10a/code/CodeModals.tsx', text: 'HEAD', reason: 'The git name of the checked-out commit when no branch is checked out' },
  { file: 'views/GitHubOpenDialog.tsx', text: 'main', reason: 'An example branch name (git)' },
  { file: 'views/GitHubOpenDialog.tsx', text: 'notes/', reason: EXAMPLE },
  { file: 'views/GymView.tsx', text: 'PR', reason: 'The weightlifters\' abbreviation of "personal record", used as it is in every language' },
  { file: 'views/m10a/code/CodeModals.tsx', text: 'PR', reason: 'The abbreviation of "pull request", used as it is in every language' },
  { file: 'views/HabitFormModal.tsx', text: 'L, min, km', reason: 'Example units of a habit\'s target' },
  { file: 'views/ImportWizardPanels.tsx', text: 'UTF-8', reason: 'The name of a text encoding' },
  { file: 'views/ImportWizardPanels.tsx', text: 'Windows-1250', reason: 'The name of a text encoding' },
  { file: 'views/ImportWizardPanels.tsx', text: 'ISO-8859-2', reason: 'The name of a text encoding' },
  { file: 'views/ImportWizardPanels.tsx', text: 'UTF-16', reason: 'The name of a text encoding' },
  { file: 'views/ImportWizardPanels.tsx', text: '{{Title}}', reason: EXAMPLE + ' (the template placeholder syntax)' },
  { file: 'views/ImportWizardPanels.tsx', text: 'CRM/{{Status}}', reason: EXAMPLE + ' (the template placeholder syntax)' },
  { file: 'views/ImportWizardPanels.tsx', text: 'KB', reason: UNIT },
  { file: 'views/RemotePublishPanel.tsx', text: 'docs', reason: EXAMPLE },
  { file: 'views/RemotePublishPanel.tsx', text: 'Public/Notes', reason: EXAMPLE },
  { file: 'views/SettingsAutomationM9b.tsx', text: 'BRULION_APP_HOOK_TOKEN', reason: 'The name of an environment variable' },
  { file: 'views/SettingsFlashcardsCard.tsx', text: 'FSRS custom', reason: 'The name of the scheduling algorithm and its variant: a proper name' },
  { file: 'views/SettingsFlashcardsCard.tsx', text: 'FSRS-6', reason: 'The name of the scheduling algorithm: a proper name' },
  { file: 'views/SettingsSystemSection.tsx', text: 'brulion-cli app capture', reason: 'A command line to copy' },
  { file: 'views/SettingsSystemSection.tsx', text: 'brulion-cli app state', reason: 'A command line to copy' },
  { file: 'views/SettingsView.tsx', text: 'application/json', reason: 'A MIME type, sent as written' },
  { file: 'views/SettingsView.tsx', text: 'text/plain', reason: 'A MIME type, sent as written' },
  { file: 'views/SettingsView.tsx', text: 'application/x-www-form-urlencoded', reason: 'A MIME type, sent as written' },
  { file: 'views/WebClipperCard.tsx', text: '## Clippings', reason: 'The default value of the heading, a Markdown heading the clipper writes as it is' },
  { file: 'views/WebClipperCard.tsx', text: 'calcbkckojhmdfecpcohaangneahmkgg', reason: 'An example browser extension id' },
  { file: 'views/m10a/code/CodeTerminalPanel.tsx', text: 'ms', reason: UNIT },
  { file: 'views/m10a/ink/InkControls.tsx', text: 'px', reason: UNIT },
];
