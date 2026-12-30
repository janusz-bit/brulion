import { Copy, FolderInput, PencilLine, Save, Trash2 } from 'lucide-react';
import { useRef, useState, type ReactNode } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import '@/styles/views/ComponentGallery.css';
import {
  Badge,
  BRULION_ICONS,
  BrulionIcon,
  Button,
  Chip,
  EmbedFrame,
  EmptyState,
  Field,
  Kbd,
  Menu,
  Modal,
  Popover,
  SegmentedControl,
  Spinner,
  Switch,
  ToastStack,
  Tooltip,
  TooltipBubble,
  type BadgeKind,
  type BrulionIconName,
  type ButtonVariant,
  type ChipKind,
  type MenuEntry,
} from '..';

const BUTTON_VARIANTS: ButtonVariant[] = ['primary', 'secondary', 'ghost', 'danger'];
const CHIP_KINDS: ChipKind[] = [
  'neutral',
  'due',
  'reminder',
  'overdue',
  'scheduled',
  'recurrence',
  'done',
  'tag',
  'agent',
  'accent',
];
const BADGE_KINDS: BadgeKind[] = ['neutral', 'danger', 'agent', 'accent', 'success', 'warning', 'info'];
const ICON_NAMES = Object.keys(BRULION_ICONS).sort() as BrulionIconName[];
const noop = () => {};

/**
 * One section per shared component: `names` lists the exports of `web/src/components` it shows
 * (`ComponentGallery.test.tsx` fails when an exported component has no section).
 */
function Section({ names, children }: { names: string[]; children: ReactNode }) {
  return (
    <section className="cg-section" data-gallery-section={names.join(' ')}>
      <h3 className="cg-section__title">
        {names.map((name) => (
          <code key={name}>{name}</code>
        ))}
      </h3>
      <div className="cg-section__body">{children}</div>
    </section>
  );
}

/** One state of a component, named under it. */
function State({ label, children }: { label: string; children: ReactNode }) {
  return (
    <figure className="cg-state">
      <div className="cg-state__sample">{children}</div>
      <figcaption className="cg-state__label">{label}</figcaption>
    </figure>
  );
}

/**
 * The component gallery (palette → Component gallery, `brulion-cli app command
 * component-gallery-open`): every shared component of `web/src/components` in each state its
 * props give, in the current theme, so one picture per theme shows them all. Overlays are drawn
 * open in place (`strategy="inline"`), each with a trigger that opens it for real. Hover and press
 * cannot be forced without test-only CSS and are not faked here.
 */
export function ComponentGallery() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.componentGalleryOpen);
  const setOpen = useAppStore((s) => s.setComponentGalleryOpen);
  const dark = useAppStore((s) => s.dark);
  const setAppearance = useAppStore((s) => s.setAppearance);

  const [segmented, setSegmented] = useState<'outline' | 'document' | 'reading'>('outline');
  const [switchOn, setSwitchOn] = useState(true);
  const [switchOff, setSwitchOff] = useState(false);
  const [fieldValue, setFieldValue] = useState('Zażółć gęślą jaźń');
  const [showHidden, setShowHidden] = useState(true);
  const [sortBy, setSortBy] = useState<'name' | 'date'>('name');
  const [modalOpen, setModalOpen] = useState(false);
  const [popoverOpen, setPopoverOpen] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const popoverTriggerRef = useRef<HTMLButtonElement | null>(null);
  const menuTriggerRef = useRef<HTMLButtonElement | null>(null);
  const tooltipAnchorRef = useRef<HTMLButtonElement | null>(null);

  const close = () => setOpen(false);

  const menuEntries: MenuEntry[] = [
    { id: 'rename', label: t('treeCtxRename'), icon: <PencilLine size={15} />, shortcut: 'F2', run: noop },
    { id: 'move', label: t('treeCtxMoveTo'), icon: <FolderInput size={15} />, run: noop },
    { id: 'copy', label: t('treeCtxCopyLink'), icon: <Copy size={15} />, disabled: true, run: noop },
    { id: 'long', label: t('gallerySampleLong'), run: noop },
    { kind: 'separator', id: 'sep-1' },
    {
      kind: 'checkbox',
      id: 'hidden',
      label: t('gallerySampleShowHidden'),
      checked: showHidden,
      keepOpen: true,
      run: () => setShowHidden((v) => !v),
    },
    {
      kind: 'group',
      id: 'sort',
      label: t('gallerySampleMenuGroup'),
      entries: [
        {
          kind: 'radio',
          id: 'sort-name',
          label: t('gallerySampleSortName'),
          checked: sortBy === 'name',
          run: () => setSortBy('name'),
        },
        {
          kind: 'radio',
          id: 'sort-date',
          label: t('gallerySampleSortDate'),
          checked: sortBy === 'date',
          run: () => setSortBy('date'),
        },
      ],
    },
    { kind: 'separator', id: 'sep-2' },
    { id: 'delete', label: t('delete'), icon: <Trash2 size={15} />, danger: true, run: noop },
  ];

  return (
    <Modal open={open} onClose={close} ariaLabel={t('galleryTitle')} className="component-gallery">
      <div className="cg" data-testid="component-gallery">
        <header className="cg-head">
          <div className="cg-head__text">
            <h2 className="cg-head__title">{t('galleryTitle')}</h2>
            <p className="cg-head__intro">{t('galleryIntro')}</p>
          </div>
          <SegmentedControl
            role="radiogroup"
            ariaLabel={t('galleryTheme')}
            value={dark ? 'dark' : 'light'}
            onChange={(value) =>
              void setAppearance({ themeMode: value, dark: value === 'dark' })
            }
            options={[
              { value: 'dark', label: t('galleryThemeDark') },
              { value: 'light', label: t('galleryThemeLight') },
            ]}
            testIdPrefix="component-gallery-theme"
          />
          <Button variant="secondary" onClick={close} data-testid="component-gallery-close">
            {t('close')}
          </Button>
        </header>

        <div className="cg-body">
          <Section names={['Button']}>
            {BUTTON_VARIANTS.map((variant) => (
              <div key={variant} className="cg-row">
                <State label={`${variant} · ${t('galleryStateRest')}`}>
                  <Button variant={variant}>{t('gallerySampleAction')}</Button>
                </State>
                <State label={`${variant} · ${t('galleryStateDisabled')}`}>
                  <Button variant={variant} disabled>
                    {t('gallerySampleAction')}
                  </Button>
                </State>
                <State label={`${variant} · ${t('galleryStateLoading')}`}>
                  <Button variant={variant} loading>
                    {t('gallerySampleAction')}
                  </Button>
                </State>
                <State label={`${variant} · sm`}>
                  <Button variant={variant} size="sm" icon={<Save size={14} />}>
                    {t('gallerySampleAction')}
                  </Button>
                </State>
              </div>
            ))}
            <div className="cg-row">
              <State label={`icon · ${t('galleryStateRest')}`}>
                <Button variant="icon" aria-label={t('gallerySampleAction')} title={t('gallerySampleAction')}>
                  <Save size={16} />
                </Button>
              </State>
              <State label={`icon · ${t('galleryStateSelected')}`}>
                <Button
                  variant="icon"
                  aria-pressed
                  aria-label={t('gallerySampleAction')}
                  title={t('gallerySampleAction')}
                >
                  <Save size={16} />
                </Button>
              </State>
              <State label={`icon · ${t('galleryStateDisabled')}`}>
                <Button
                  variant="icon"
                  disabled
                  aria-label={t('gallerySampleAction')}
                  title={t('gallerySampleAction')}
                >
                  <Save size={16} />
                </Button>
              </State>
              <State label={t('galleryStateLong')}>
                <Button variant="secondary">{t('gallerySampleLong')}</Button>
              </State>
            </div>
          </Section>

          <Section names={['Chip']}>
            <div className="cg-row">
              {CHIP_KINDS.map((kind) => (
                <State key={kind} label={kind}>
                  <Chip kind={kind}>{kind === 'tag' ? `#${t('gallerySampleTag')}` : t('gallerySampleTag')}</Chip>
                </State>
              ))}
            </div>
            <div className="cg-row">
              <State label={`onClick · ${t('galleryStateRest')}`}>
                <Chip kind="neutral" onClick={noop} ariaPressed={false}>
                  {t('gallerySampleTag')}
                </Chip>
              </State>
              <State label={`onClick · ${t('galleryStateSelected')}`}>
                <Chip kind="accent" active onClick={noop} ariaPressed>
                  {t('gallerySampleTag')}
                </Chip>
              </State>
              <State label={t('galleryStateLong')}>
                <Chip kind="tag">{t('gallerySampleLong')}</Chip>
              </State>
            </div>
          </Section>

          <Section names={['Badge']}>
            <div className="cg-row">
              {BADGE_KINDS.map((kind) => (
                <State key={kind} label={kind}>
                  <Badge kind={kind}>12</Badge>
                </State>
              ))}
              <State label={t('galleryStateLong')}>
                <Badge kind="warning">{t('gallerySampleLong')}</Badge>
              </State>
            </div>
          </Section>

          <Section names={['SegmentedControl']}>
            <div className="cg-row">
              <State label="tablist">
                <SegmentedControl
                  ariaLabel={t('gallerySampleMenu')}
                  value={segmented}
                  onChange={setSegmented}
                  options={[
                    { value: 'outline', label: t('gallerySampleSortName') },
                    { value: 'document', label: t('gallerySampleSortDate') },
                    { value: 'reading', label: t('gallerySampleTag'), disabled: true },
                  ]}
                />
              </State>
              <State label="radiogroup · block">
                <div className="cg-narrow-box">
                  <SegmentedControl
                    role="radiogroup"
                    block
                    ariaLabel={t('galleryTheme')}
                    value={segmented}
                    onChange={setSegmented}
                    options={[
                      { value: 'outline', label: t('galleryThemeDark') },
                      { value: 'document', label: t('galleryThemeLight') },
                      { value: 'reading', label: t('gallerySampleLong') },
                    ]}
                  />
                </div>
              </State>
            </div>
          </Section>

          <Section names={['Switch']}>
            <div className="cg-row">
              <State label={t('galleryStateOff')}>
                <Switch checked={switchOff} onChange={setSwitchOff} aria-label={t('gallerySampleSwitch')} />
              </State>
              <State label={t('galleryStateOn')}>
                <Switch checked={switchOn} onChange={setSwitchOn} aria-label={t('gallerySampleSwitch')} />
              </State>
              <State label={`${t('galleryStateOff')} · ${t('galleryStateDisabled')}`}>
                <Switch checked={false} onChange={noop} disabled aria-label={t('gallerySampleSwitch')} />
              </State>
              <State label={`${t('galleryStateOn')} · ${t('galleryStateDisabled')}`}>
                <Switch checked onChange={noop} disabled aria-label={t('gallerySampleSwitch')} />
              </State>
              <State label={t('galleryStateBusy')}>
                <Switch checked onChange={noop} busy aria-label={t('gallerySampleSwitch')} />
              </State>
              <State label="label">
                <Switch checked={switchOn} onChange={setSwitchOn} label={t('gallerySampleSwitch')} />
              </State>
            </div>
          </Section>

          <Section names={['Field']}>
            <div className="cg-grid">
              <Field label={t('gallerySampleField')}>
                {(control) => (
                  <input {...control} value={fieldValue} onChange={(e) => setFieldValue(e.target.value)} />
                )}
              </Field>
              <Field label={t('gallerySampleField')} hint={t('gallerySampleFieldHint')} required>
                {(control) => <input {...control} defaultValue="" />}
              </Field>
              <Field label={t('gallerySampleField')} error={t('gallerySampleFieldError')} required>
                {(control) => <input {...control} defaultValue="" />}
              </Field>
              <Field label={t('gallerySampleField')} hint={t('galleryStateDisabled')}>
                {(control) => <input {...control} defaultValue={fieldValue} disabled />}
              </Field>
              <Field label={t('gallerySampleLong')}>
                {(control) => (
                  <select {...control} defaultValue="name">
                    <option value="name">{t('gallerySampleSortName')}</option>
                    <option value="date">{t('gallerySampleSortDate')}</option>
                  </select>
                )}
              </Field>
              <Field label={t('gallerySampleField')} labelHidden hint={t('gallerySampleFieldHint')}>
                {(control) => <input {...control} placeholder={t('gallerySampleField')} />}
              </Field>
            </div>
          </Section>

          <Section names={['Popover']}>
            <div className="cg-row">
              <State label={t('galleryStateOpen')}>
                <Popover
                  open
                  onClose={noop}
                  anchor={null}
                  strategy="inline"
                  aria-label={t('gallerySamplePopover')}
                >
                  <p className="cg-popover-text">{t('gallerySamplePopover')}</p>
                  <Button variant="primary" size="sm">
                    {t('gallerySampleAction')}
                  </Button>
                </Popover>
              </State>
              <State label={t('galleryOpenForReal')}>
                <Button
                  ref={popoverTriggerRef}
                  variant="secondary"
                  aria-haspopup="dialog"
                  aria-expanded={popoverOpen}
                  data-testid="component-gallery-popover-trigger"
                  onClick={() => setPopoverOpen((v) => !v)}
                >
                  {t('galleryOpenForReal')}
                </Button>
                <Popover
                  open={popoverOpen}
                  onClose={() => setPopoverOpen(false)}
                  anchor={{ element: popoverTriggerRef.current }}
                  triggerRef={popoverTriggerRef}
                  aria-label={t('gallerySamplePopover')}
                  testId="component-gallery-popover"
                >
                  <p className="cg-popover-text">{t('gallerySamplePopover')}</p>
                  <Button variant="primary" size="sm" onClick={() => setPopoverOpen(false)}>
                    {t('gallerySampleAction')}
                  </Button>
                </Popover>
              </State>
            </div>
          </Section>

          <Section names={['Menu']}>
            <div className="cg-row">
              <State label="editor">
                <Menu
                  open
                  onClose={noop}
                  anchor={null}
                  strategy="inline"
                  aria-label={t('gallerySampleMenu')}
                  entries={menuEntries}
                />
              </State>
              <State label="m10a">
                <Menu
                  open
                  onClose={noop}
                  anchor={null}
                  strategy="inline"
                  look="m10a"
                  aria-label={t('gallerySampleMenu')}
                  entries={menuEntries}
                />
              </State>
              <State label={t('galleryOpenForReal')}>
                <Button
                  ref={menuTriggerRef}
                  variant="secondary"
                  aria-haspopup="menu"
                  aria-expanded={menuOpen}
                  data-testid="component-gallery-menu-trigger"
                  onClick={() => setMenuOpen((v) => !v)}
                >
                  {t('galleryOpenForReal')}
                </Button>
                <Menu
                  open={menuOpen}
                  onClose={() => setMenuOpen(false)}
                  anchor={{ element: menuTriggerRef.current }}
                  triggerRef={menuTriggerRef}
                  aria-label={t('gallerySampleMenu')}
                  entries={menuEntries}
                  testId="component-gallery-menu"
                  qaName="component-gallery-menu"
                  itemTestIdPrefix="component-gallery-menu-"
                />
              </State>
            </div>
          </Section>

          <Section names={['Tooltip', 'TooltipBubble']}>
            <div className="cg-row">
              <State label={t('galleryStateOpen')}>
                <div className="cg-tooltip-demo">
                  <Button
                    ref={tooltipAnchorRef}
                    variant="icon"
                    aria-label={t('gallerySampleTooltip')}
                    aria-describedby="component-gallery-tooltip-inline"
                  >
                    <BrulionIcon name="calendar" size={18} />
                  </Button>
                  <TooltipBubble
                    id="component-gallery-tooltip-inline"
                    label={t('gallerySampleTooltip')}
                    shortcut="Ctrl+Shift+C"
                    anchor={tooltipAnchorRef.current}
                    inline
                  />
                </div>
              </State>
              <State label={t('galleryOpenForReal')}>
                <Tooltip label={t('gallerySampleTooltip')} shortcut="Ctrl+Shift+C" side="bottom">
                  <Button
                    variant="icon"
                    aria-label={t('gallerySampleTooltip')}
                    data-testid="component-gallery-tooltip-trigger"
                  >
                    <BrulionIcon name="calendar" size={18} />
                  </Button>
                </Tooltip>
              </State>
            </div>
          </Section>

          <Section names={['Modal']}>
            <div className="cg-row">
              <State label={t('galleryOpenForReal')}>
                <Button
                  variant="secondary"
                  data-testid="component-gallery-modal-trigger"
                  onClick={() => setModalOpen(true)}
                >
                  {t('galleryOpenForReal')}
                </Button>
              </State>
            </div>
            <Modal
              open={modalOpen}
              onClose={() => setModalOpen(false)}
              ariaLabel={t('gallerySamplePopover')}
              className="cg-sample-modal"
            >
              <div className="cg-sample-modal__body">
                <p>{t('gallerySamplePopover')}</p>
                <Button variant="primary" onClick={() => setModalOpen(false)}>
                  {t('close')}
                </Button>
              </div>
            </Modal>
          </Section>

          <Section names={['ToastStack']}>
            <div className="cg-toasts">
              <ToastStack
                closeLabel={t('close')}
                onDismiss={noop}
                toasts={[
                  { id: 'neutral', message: t('gallerySampleToast'), tone: 'neutral' },
                  { id: 'success', message: t('gallerySampleToast'), tone: 'success' },
                  {
                    id: 'warning',
                    message: t('gallerySampleLong'),
                    tone: 'warning',
                    actionLabel: t('gallerySampleToastAction'),
                    onAction: noop,
                  },
                  { id: 'danger', message: t('gallerySampleFieldError'), tone: 'danger' },
                ]}
              />
            </div>
          </Section>

          <Section names={['EmptyState']}>
            <div className="cg-row">
              <State label={t('galleryStateRest')}>
                <EmptyState message={t('gallerySampleEmpty')} />
              </State>
              <State label="action">
                <EmptyState
                  message={t('gallerySampleEmpty')}
                  action={<Button variant="primary">{t('gallerySampleAction')}</Button>}
                />
              </State>
            </div>
          </Section>

          <Section names={['Kbd']}>
            <div className="cg-row">
              <State label="1">
                <Kbd>Esc</Kbd>
              </State>
              <State label="2">
                <span className="cg-keys">
                  <Kbd>Ctrl</Kbd>
                  <Kbd>K</Kbd>
                </span>
              </State>
              <State label="3">
                <span className="cg-keys">
                  <Kbd>Ctrl</Kbd>
                  <Kbd>Shift</Kbd>
                  <Kbd>P</Kbd>
                </span>
              </State>
            </div>
          </Section>

          <Section names={['Spinner']}>
            <div className="cg-row">
              <State label="14 px">
                <Spinner />
              </State>
              <State label="20 px">
                <Spinner size={20} />
              </State>
              <State label="label">
                <Spinner label={t('galleryStateLoading')} />
              </State>
            </div>
          </Section>

          <Section names={['BrulionIcon']}>
            <ul className="cg-icons">
              {ICON_NAMES.map((name) => (
                <li key={name} className="cg-icons__item">
                  <BrulionIcon name={name} size={20} />
                  <code className="cg-icons__name">{name}</code>
                </li>
              ))}
            </ul>
          </Section>

          <Section names={['EmbedFrame']}>
            <div className="cg-row">
              <State label={t('xEmbedOfflineCard')}>
                <EmbedFrame
                  src="about:blank"
                  title={t('richInlineKindMediaEmbed')}
                  sandbox=""
                  width={240}
                  height={90}
                />
              </State>
            </div>
          </Section>

          <section className="cg-section">
            <h3 className="cg-section__title">{t('galleryNarrow')}</h3>
            <div className="cg-narrow" data-testid="component-gallery-narrow">
              <Field label={t('gallerySampleLong')} hint={t('gallerySampleFieldHint')}>
                {(control) => <input {...control} defaultValue={t('gallerySampleLong')} />}
              </Field>
              <Switch checked={switchOn} onChange={setSwitchOn} label={t('gallerySampleLong')} />
              <div className="cg-row">
                <Button variant="primary">{t('gallerySampleLong')}</Button>
                <Chip kind="tag">{t('gallerySampleLong')}</Chip>
              </div>
              <Menu
                open
                onClose={noop}
                anchor={null}
                strategy="inline"
                aria-label={t('gallerySampleMenu')}
                entries={menuEntries.slice(0, 4)}
              />
            </div>
          </section>
        </div>
      </div>
    </Modal>
  );
}
