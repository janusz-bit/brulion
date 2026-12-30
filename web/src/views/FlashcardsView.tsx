import {
  ArrowLeft,
  Check,
  CheckCircle2,
  FileText,
  Image as ImageIcon,
  Keyboard,
  Layers,
  RotateCcw,
  Settings,
  Sparkles,
  Undo2,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, Chip, EmptyState, Kbd, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { FlashcardOcclusionImage, FlashcardOcclusionMask, FlashcardRating } from '@/rpc';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { resolveNoteAssetUrl } from '@/shell/assetUrls';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';
import {
  EditMasksButton,
  OcclusionEditor,
  OcclusionPicture,
  occlusionImageTarget,
} from './FlashcardsOcclusion';
import { FlashcardsSettingsModal } from './FlashcardsSettingsModal';
import '@/styles/views/FlashcardsView.css';

type FlashcardsTab = 'review' | 'stats' | 'pictures';

/** A picture of a deck note open in the occlusion editor. */
interface EditedPicture {
  pageId: string;
  image: string;
  imageLine: number;
  masks: FlashcardOcclusionMask[];
}

interface DiffToken {
  text: string;
  kind: 'eq' | 'del' | 'ins';
}

interface CompareResult {
  exact: boolean;
  percent: number;
  typedTokens: DiffToken[];
  expectedTokens: DiffToken[];
}

function normalizeAnswer(raw: string): string {
  return raw.trim().replace(/\s+/g, ' ').toLowerCase();
}

function lcsDiff(a: string[], b: string[]): { aTokens: DiffToken[]; bTokens: DiffToken[]; matched: number } {
  const m = a.length;
  const n = b.length;
  const dp: number[][] = Array.from({ length: m + 1 }, () =>
    Array.from({ length: n + 1 }, () => 0),
  );
  for (let i = m - 1; i >= 0; i--) {
    const row = dp[i]!;
    const nextRow = dp[i + 1]!;
    for (let j = n - 1; j >= 0; j--) {
      row[j] =
        a[i]!.toLowerCase() === b[j]!.toLowerCase()
          ? 1 + (nextRow[j + 1] ?? 0)
          : Math.max(nextRow[j] ?? 0, row[j + 1] ?? 0);
    }
  }

  const aTokens: DiffToken[] = [];
  const bTokens: DiffToken[] = [];
  let i = 0;
  let j = 0;
  let matched = 0;
  while (i < m && j < n) {
    if (a[i]!.toLowerCase() === b[j]!.toLowerCase()) {
      aTokens.push({ text: a[i]!, kind: 'eq' });
      bTokens.push({ text: b[j]!, kind: 'eq' });
      matched++;
      i++;
      j++;
    } else if ((dp[i + 1]?.[j] ?? 0) >= (dp[i]?.[j + 1] ?? 0)) {
      aTokens.push({ text: a[i]!, kind: 'del' });
      i++;
    } else {
      bTokens.push({ text: b[j]!, kind: 'ins' });
      j++;
    }
  }
  while (i < m) {
    aTokens.push({ text: a[i]!, kind: 'del' });
    i++;
  }
  while (j < n) {
    bTokens.push({ text: b[j]!, kind: 'ins' });
    j++;
  }
  return { aTokens, bTokens, matched };
}

function compareTypedAnswer(typed: string, expected: string): CompareResult {
  const normTyped = normalizeAnswer(typed);
  const normExp = normalizeAnswer(expected);
  if (normTyped === normExp) {
    return {
      exact: true,
      percent: 100,
      typedTokens: [{ text: typed.trim(), kind: 'eq' }],
      expectedTokens: [{ text: expected.trim(), kind: 'eq' }],
    };
  }

  const useChars = expected.trim().length <= 40 && typed.trim().length <= 40;
  const aUnits = useChars ? Array.from(typed.trim()) : typed.trim().split(/(\s+)/);
  const bUnits = useChars ? Array.from(expected.trim()) : expected.trim().split(/(\s+)/);
  const { aTokens, bTokens, matched } = lcsDiff(aUnits, bUnits);
  const denom = Math.max(aUnits.length, bUnits.length, 1);
  const percent = Math.round((matched / denom) * 100);
  return {
    exact: false,
    percent,
    typedTokens: aTokens,
    expectedTokens: bTokens,
  };
}

function mergeDiffTokens(tokens: DiffToken[]): DiffToken[] {
  const out: DiffToken[] = [];
  for (const tok of tokens) {
    const prev = out[out.length - 1];
    if (prev && prev.kind === tok.kind) {
      prev.text += tok.text;
    } else {
      out.push({ ...tok });
    }
  }
  return out;
}

export function FlashcardsView() {
  const { t, tp } = useI18n();
  const cards = useAppStore((s) => s.flashcards);
  const backendDecks = useAppStore((s) => s.flashcardsDecks);
  const dueCount = useAppStore((s) => s.flashcardsDueCount);
  const reviewedToday = useAppStore((s) => s.flashcardsReviewedToday);
  const stats = useAppStore((s) => s.flashcardsStats);
  const settings = useAppStore((s) => s.flashcardsSettings);
  const extensions = useAppStore((s) => s.extensions);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const tree = useAppStore((s) => s.tree);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const attachments = useAppStore((s) => s.attachments);
  const attachmentsHydrated = useAppStore((s) => s.attachmentsHydrated);
  const paletteOpen = useAppStore((s) => s.paletteOpen);
  const switcherOpen = useAppStore((s) => s.switcherOpen);
  const shortcutsOpen = useAppStore((s) => s.shortcutsOpen);
  const conflictModalOpen = useAppStore((s) => s.conflictModalOpen);
  const reviewFlashcard = useAppStore((s) => s.reviewFlashcard);
  const undoLastFlashcardReview = useAppStore((s) => s.undoLastFlashcardReview);
  const flashcardsUndoCount = useAppStore((s) => s.flashcardsUndoSteps.length);
  const loadFlashcardsStats = useAppStore((s) => s.loadFlashcardsStats);
  const loadFlashcardsSettings = useAppStore((s) => s.loadFlashcardsSettings);
  const saveFlashcardsSettings = useAppStore((s) => s.saveFlashcardsSettings);
  const fitFlashcardsFsrs = useAppStore((s) => s.fitFlashcardsFsrs);
  const openPage = useAppStore((s) => s.openPage);
  const followLink = useAppStore((s) => s.followLink);
  const navigate = useAppStore((s) => s.navigate);
  const pushToast = useAppStore((s) => s.pushToast);
  const client = useAppStore((s) => s.client);
  const loadFlashcards = useAppStore((s) => s.loadFlashcards);
  const viewport = useViewport();
  const isPhone = viewport.mode === 'phone';

  const flashcardsExtension = useMemo(
    () =>
      extensions.find(
        (ext) =>
          ext.id === 'fiszki' ||
          ext.id === 'ext-flashcards' ||
          ext.id === 'flashcards' ||
          /^(fiszki|flashcards|lernkarten|karteikarten)$/i.test(ext.name.trim()),
      ) ?? null,
    [extensions],
  );
  const pluginDisabled = flashcardsExtension !== null && !flashcardsExtension.enabled;

  const resolveCardAssetUrl = useCallback(
    (target: string): string | null => resolveNoteAssetUrl(target, vaultPath, attachments, { attachmentsHydrated }),
    [vaultPath, attachments, attachmentsHydrated],
  );

  const [activeTab, setActiveTab] = useState<FlashcardsTab>('review');
  const [selectedDeck, setSelectedDeck] = useState<string>('all');
  const [flippedCardId, setFlippedCardId] = useState<string | null>(null);
  const [submittingCardId, setSubmittingCardId] = useState<string | null>(null);
  const [typedAnswer, setTypedAnswer] = useState('');
  const [submittedTyped, setSubmittedTyped] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsFocusFsrs, setSettingsFocusFsrs] = useState(false);
  const [pictures, setPictures] = useState<FlashcardOcclusionImage[] | null>(null);
  const [editing, setEditing] = useState<EditedPicture | null>(null);

  // The pictures of deck notes masks can be drawn over (`flashcards.due`'s `occlusionImages`).
  const loadPictures = useCallback(async () => {
    if (!client) return;
    try {
      const res = await client.call('flashcards.due', {});
      setPictures(res.occlusionImages ?? []);
    } catch {
      setPictures([]);
    }
  }, [client]);

  useEffect(() => {
    if (!pluginDisabled && activeTab === 'pictures') void loadPictures();
  }, [pluginDisabled, activeTab, loadPictures]);

  const saveMasks = useCallback(
    async (picture: EditedPicture, masks: FlashcardOcclusionMask[]) => {
      if (!client) return;
      try {
        await client.call('flashcards.saveOcclusion', {
          pageId: picture.pageId,
          image: picture.image,
          imageLine: picture.imageLine,
          masks,
        });
        pushToast({
          id: `flashcard-occlusion-saved-${Date.now()}`,
          message: t('flashcardsOcclusionSaved'),
          tone: 'success',
        });
        setEditing(null);
        await Promise.all([loadFlashcards(), loadPictures()]);
      } catch (err) {
        pushToast({
          id: `flashcard-occlusion-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      }
    },
    [client, pushToast, t, loadFlashcards, loadPictures],
  );

  const typedInputRef = useRef<HTMLInputElement | HTMLTextAreaElement | null>(null);
  const firstRateBtnRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (pluginDisabled) return;
    void loadFlashcardsSettings();
    void loadFlashcardsStats();
  }, [pluginDisabled, loadFlashcardsSettings, loadFlashcardsStats]);

  useEffect(() => {
    if (pluginDisabled) return;
    if (activeTab === 'stats') {
      void loadFlashcardsStats();
    }
  }, [pluginDisabled, activeTab, loadFlashcardsStats]);

  const typeAnswerEnabled = Boolean(settings?.typeAnswer);

  const decks = useMemo(() => {
    if (backendDecks.length > 0) {
      return backendDecks.map((d) => ({
        id: d.id,
        name: d.name,
        depth: d.depth,
        count: d.dueCount + d.newCount,
      }));
    }
    const counts = new Map<string, { name: string; depth: number; count: number }>();
    for (const card of cards) {
      const parts = card.deck.split('/').filter(Boolean);
      if (parts.length <= 1) {
        const prev = counts.get(card.deck);
        counts.set(card.deck, { name: card.deck, depth: 0, count: (prev?.count ?? 0) + 1 });
      } else {
        let prefix = '';
        parts.forEach((part, depth) => {
          prefix = prefix ? `${prefix}/${part}` : part;
          const prev = counts.get(prefix);
          counts.set(prefix, { name: part, depth, count: (prev?.count ?? 0) + 1 });
        });
      }
    }
    return Array.from(counts.entries()).map(([id, info]) => ({ id, ...info }));
  }, [backendDecks, cards]);

  const visibleCards = useMemo(() => {
    if (selectedDeck === 'all') return cards;
    return cards.filter((c) => {
      if (c.decks && c.decks.length > 0) {
        return c.decks.some((d) => d === selectedDeck || d.startsWith(`${selectedDeck}/`));
      }
      return c.deck === selectedDeck || c.deck.startsWith(`${selectedDeck}/`);
    });
  }, [cards, selectedDeck]);

  const activeCard = visibleCards[0] ?? null;
  // A card's Markdown is drawn as in the note (bold, links, highlights), as v0.38 did; a link
  // opens like one in its note (relative to it), a page that does not exist as a new empty one.
  const openCardLink = (title: string) =>
    void followLink(title, activeCard ? { fromPageId: activeCard.pageId } : undefined);
  const flipped = activeCard !== null && flippedCardId === activeCard.id;
  const isMultilineAnswer = Boolean(activeCard?.back.includes('\n'));

  useEffect(() => {
    setTypedAnswer('');
    setSubmittedTyped(null);
  }, [activeCard?.id, typeAnswerEnabled, activeTab]);

  useEffect(() => {
    if (typeAnswerEnabled && activeCard && activeTab === 'review' && !settingsOpen) {
      queueMicrotask(() => {
        typedInputRef.current?.focus();
      });
    }
  }, [activeCard?.id, typeAnswerEnabled, activeTab, settingsOpen]);

  useEffect(() => {
    if (flipped && activeTab === 'review') {
      queueMicrotask(() => {
        firstRateBtnRef.current?.focus();
      });
    }
  }, [flipped, activeTab]);

  const pageTitleMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const folder of tree?.folders ?? []) {
      for (const page of folder.pages) {
        map.set(page.id, page.title);
      }
    }
    return map;
  }, [tree]);

  const isSubmittingCurrent = activeCard !== null && submittingCardId === activeCard.id;

  const formatInterval = useCallback(
    (days: number | undefined): string => {
      if (days == null || !Number.isFinite(days)) return '—';
      if (days < 1) {
        const mins = Math.max(1, Math.round(days * 1440));
        return t('flashcardsIntervalMinutes', { count: mins });
      }
      if (days < 30) {
        return t('flashcardsIntervalDays', { count: Math.max(1, Math.round(days)) });
      }
      if (days < 365) {
        const months = Number((days / 30).toFixed(1));
        return t('flashcardsIntervalMonths', { count: months });
      }
      const years = Number((days / 365).toFixed(1));
      return t('flashcardsIntervalYears', { count: years });
    },
    [t],
  );

  const handleCheckTyped = useCallback(() => {
    if (!activeCard) return;
    const trimmed = typedAnswer.trim();
    setSubmittedTyped(trimmed.length > 0 ? trimmed : null);
    setFlippedCardId(activeCard.id);
  }, [activeCard, typedAnswer]);

  const handleDontKnow = useCallback(() => {
    if (!activeCard) return;
    setSubmittedTyped(null);
    setFlippedCardId(activeCard.id);
  }, [activeCard]);

  const handleRate = useCallback(
    async (rating: FlashcardRating) => {
      if (!activeCard || submittingCardId === activeCard.id) return;
      const cardId = activeCard.id;
      setSubmittingCardId(cardId);
      try {
        await reviewFlashcard(cardId, rating);
        setFlippedCardId(null);
        setSubmittedTyped(null);
        setTypedAnswer('');
      } catch (err) {
        pushToast({
          id: `flashcard-rate-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setSubmittingCardId((prev) => (prev === cardId ? null : prev));
      }
    },
    [activeCard, submittingCardId, reviewFlashcard, pushToast],
  );

  const [undoing, setUndoing] = useState(false);
  const handleUndo = useCallback(async () => {
    if (undoing || flashcardsUndoCount === 0) return;
    setUndoing(true);
    try {
      const undone = await undoLastFlashcardReview();
      if (undone) {
        setFlippedCardId(null);
        setSubmittedTyped(null);
        setTypedAnswer('');
      }
    } catch (err) {
      pushToast({
        id: `flashcard-undo-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setUndoing(false);
    }
  }, [undoing, flashcardsUndoCount, undoLastFlashcardReview, pushToast]);

  const toggleTypeAnswer = useCallback(() => {
    void saveFlashcardsSettings({ typeAnswer: !typeAnswerEnabled }).catch((err) => {
      pushToast({
        id: `flashcard-type-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
  }, [saveFlashcardsSettings, typeAnswerEnabled, pushToast]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        pluginDisabled ||
        settingsOpen ||
        paletteOpen ||
        switcherOpen ||
        shortcutsOpen ||
        conflictModalOpen ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      ) {
        return;
      }

      const target = event.target instanceof HTMLElement ? event.target : null;
      const inInput = Boolean(
        target &&
          (target.tagName === 'INPUT' ||
            target.tagName === 'TEXTAREA' ||
            target.tagName === 'SELECT' ||
            target.isContentEditable),
      );
      if (inInput) return;

      if (event.shiftKey && (event.key === 'T' || event.key === 't')) {
        event.preventDefault();
        toggleTypeAnswer();
        return;
      }
      if (!event.shiftKey && (event.key === 's' || event.key === 'S')) {
        event.preventDefault();
        setActiveTab((prev) => (prev === 'stats' ? 'review' : 'stats'));
        return;
      }
      if (event.key === ',') {
        event.preventDefault();
        setSettingsFocusFsrs(false);
        setSettingsOpen(true);
        return;
      }

      if (activeTab !== 'review' || !activeCard || isSubmittingCurrent) return;

      if (!flipped && (event.key === ' ' || event.key === 'Enter')) {
        if (target?.closest('button, a') && !target.closest('[data-testid="flashcard-stage"]')) {
          return;
        }
        event.preventDefault();
        if (typeAnswerEnabled) {
          handleCheckTyped();
        } else {
          setFlippedCardId(activeCard.id);
        }
        return;
      }

      if (
        flipped &&
        (event.key === '1' || event.key === '2' || event.key === '3' || event.key === '4')
      ) {
        event.preventDefault();
        void handleRate(Number(event.key) as FlashcardRating);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    pluginDisabled,
    activeCard,
    activeTab,
    flipped,
    isSubmittingCurrent,
    paletteOpen,
    switcherOpen,
    shortcutsOpen,
    conflictModalOpen,
    settingsOpen,
    typeAnswerEnabled,
    toggleTypeAnswer,
    handleCheckTyped,
    handleRate,
  ]);

  const compare = useMemo(() => {
    if (!flipped || !activeCard || !submittedTyped) return null;
    return compareTypedAnswer(submittedTyped, activeCard.back);
  }, [flipped, activeCard, submittedTyped]);

  const hasNoCards = cards.length === 0 && reviewedToday === 0;
  const totalSession = reviewedToday + dueCount;
  const progressPct =
    totalSession > 0 ? Math.round((reviewedToday / totalSession) * 100) : hasNoCards ? 0 : 100;

  const ratingOptions: Array<{
    rating: FlashcardRating;
    label: string;
    tone: 'again' | 'hard' | 'good' | 'easy';
  }> = [
    { rating: 1, label: t('flashcardsRateAgain'), tone: 'again' },
    { rating: 2, label: t('flashcardsRateHard'), tone: 'hard' },
    { rating: 3, label: t('flashcardsRateGood'), tone: 'good' },
    { rating: 4, label: t('flashcardsRateEasy'), tone: 'easy' },
  ];

  const sourceTitle = activeCard
    ? (pageTitleMap.get(activeCard.pageId) ?? t('flashcardsOpenSource'))
    : '';

  const activityDays = stats?.dailyReviews ?? [];
  const activityTotals = useMemo(() => {
    let again = 0;
    let hard = 0;
    let good = 0;
    let easy = 0;
    let maxDay = 0;
    for (const d of activityDays) {
      again += d.again;
      hard += d.hard;
      good += d.good;
      easy += d.easy;
      maxDay = Math.max(maxDay, d.again + d.hard + d.good + d.easy);
    }
    return { again, hard, good, easy, total: again + hard + good + easy, maxDay };
  }, [activityDays]);

  const forecastDays = stats?.forecast7d ?? [];
  const forecastMax = useMemo(
    () => forecastDays.reduce((m, d) => Math.max(m, d.count), 0),
    [forecastDays],
  );

  const fsrsLogged = stats?.loggedReviews ?? 0;
  const fsrsNeeded = stats?.minReviewsForFit ?? 64;
  const fsrsCanFit = fsrsLogged >= fsrsNeeded;
  const fsrsCustom = settings?.usingCustomWeights ?? stats?.usingCustomWeights ?? false;
  const fsrsProgressPct = Math.min(100, Math.round((fsrsLogged / Math.max(1, fsrsNeeded)) * 100));

  if (pluginDisabled && flashcardsExtension) {
    return (
      <div className="view-container" data-testid="flashcards-view">
        <div className="habits-empty-wrap" data-testid="flashcards-plugin-disabled">
          <EmptyState message={t('flashcardsPluginDisabled')} />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="flashcards-plugin-enable-btn"
            onClick={() => {
              void toggleExtension(flashcardsExtension.id, true).catch((err) => {
                pushToast({
                  id: `flashcards-plugin-enable-err-${Date.now()}`,
                  message: err instanceof Error ? err.message : String(err),
                  tone: 'danger',
                });
              });
            }}
          >
            {t('gymPluginEnable')}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="view-container" data-testid="flashcards-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navFlashcards')}</h1>
          <p className="view-subtitle">{t('flashcardsSubtitle')}</p>
        </div>
        <div className="flashcards-header-right">
          <span className="voice-meta view-count-summary" data-testid="flashcards-summary">
            {t('flashcardsDueSummary', { due: dueCount, reviewed: reviewedToday })}
          </span>
          <SegmentedControl<FlashcardsTab>
            role="tablist"
            className="flashcards-tabs"
            testIdPrefix="flashcards-tab"
            ariaLabel={t('navFlashcards')}
            value={activeTab}
            onChange={setActiveTab}
            options={[
              { value: 'review', label: t('flashcardsTabReview') },
              { value: 'stats', label: t('flashcardsTabStats') },
              { value: 'pictures', label: t('flashcardsTabPictures') },
            ]}
          />
          {flashcardsUndoCount > 0 ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="flashcards-undo-btn"
              aria-label={t('commonUndo')}
              title={t('commonUndo')}
              disabled={undoing}
              icon={<Undo2 size={14} />}
              onClick={() => void handleUndo()}
            >
              {!isPhone ? t('commonUndo') : null}
            </Button>
          ) : null}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="flashcards-settings-btn"
            data-testid="flashcards-settings-btn"
            aria-label={t('flashcardsSettingsBtn')}
            title={t('flashcardsSettingsBtn')}
            icon={<Settings size={16} />}
            onClick={() => {
              setSettingsFocusFsrs(false);
              setSettingsOpen(true);
            }}
          />
        </div>
      </header>

      {activeTab === 'review' ? (
        <div role="tabpanel" aria-label={t('flashcardsTabReview')}>
          <div className="flashcards-progress">
            <div className="flashcards-progress__head">
              <span className="voice-meta">
                {t('flashcardsProgress', { done: reviewedToday, total: totalSession })}
              </span>
              <span className="voice-meta">{progressPct}%</span>
            </div>
            <div
              className="flashcards-progress__track"
              role="progressbar"
              aria-valuenow={reviewedToday}
              aria-valuemin={0}
              aria-valuemax={totalSession}
              aria-label={t('flashcardsProgress', { done: reviewedToday, total: totalSession })}
            >
              <div className="flashcards-progress__fill" style={{ width: `${progressPct}%` }} />
            </div>
          </div>

          <div
            className="filter-row flashcards-filter-row"
            role="group"
            aria-label={t('flashcardsDeckAll')}
          >
            <Chip
              kind="neutral"
              active={selectedDeck === 'all'}
              icon={<Layers size={12} />}
              onClick={() => setSelectedDeck('all')}
            >
              {t('flashcardsDeckAll')} <span className="voice-meta">{cards.length}</span>
            </Chip>
            {decks.map((deck) => (
              <Chip
                key={deck.id}
                kind="tag"
                active={selectedDeck === deck.id}
                onClick={() => setSelectedDeck(deck.id)}
              >
                {deck.name} <span className="voice-meta">{deck.count}</span>
              </Chip>
            ))}
            <button
              type="button"
              className={`b-chip b-chip--interactive flashcards-type-toggle ${typeAnswerEnabled ? 'b-chip--active' : ''}`.trim()}
              data-testid="flashcards-type-toggle"
              aria-pressed={typeAnswerEnabled}
              onClick={toggleTypeAnswer}
            >
              <Keyboard size={12} aria-hidden="true" />
              <span>{t('flashcardsTypeAnswer')}</span>
            </button>
          </div>

          {!activeCard ? (
            <div className="flashcards-empty" data-testid="flashcards-empty">
              <CheckCircle2 size={32} className="flashcards-empty__icon" aria-hidden="true" />
              <h2 className="flashcards-empty__title">
                {hasNoCards ? t('flashcardsNoCardsTitle') : t('flashcardsAllCaughtUpTitle')}
              </h2>
              <p className="flashcards-empty__desc">
                {hasNoCards
                  ? t('flashcardsNoCardsDesc')
                  : t('flashcardsAllCaughtUpDesc', { reviewed: reviewedToday })}
              </p>
              <div className="flashcards-empty__actions">
                {selectedDeck !== 'all' && cards.length > 0 ? (
                  <Button
                    variant="primary"
                    icon={<RotateCcw size={14} />}
                    onClick={() => setSelectedDeck('all')}
                  >
                    {t('flashcardsResetDeckFilter')}
                  </Button>
                ) : (
                  <Button
                    variant="secondary"
                    onClick={() => void navigate({ destination: 'journal' })}
                  >
                    {t('flashcardsBackToJournal')}
                  </Button>
                )}
              </div>
            </div>
          ) : (
            <section
              className="flashcard-stage"
              data-testid="flashcard-stage"
              data-card-id={activeCard.id}
              data-flipped={flipped ? 'true' : 'false'}
            >
              <div className="flashcard-card">
                <div className="flashcard-card__meta">
                  <div className="flashcard-card__meta-left">
                    <Chip kind="tag">{activeCard.deck}</Chip>
                    <Badge>{tp('flashcardsReps', activeCard.reps)}</Badge>
                    <Badge>{t('flashcardsIntervalDays', { count: activeCard.intervalDays })}</Badge>
                    {activeCard.occlusion ? (
                      <EditMasksButton
                        onClick={() => {
                          const occ = activeCard.occlusion!;
                          setEditing({
                            pageId: activeCard.pageId,
                            image: occ.image,
                            imageLine: occ.imageLine,
                            masks: occ.masks,
                          });
                          setActiveTab('pictures');
                        }}
                      />
                    ) : null}
                  </div>
                  <button
                    type="button"
                    className="flashcard-source-link"
                    onClick={() =>
                      void openPage(activeCard.pageId, {
                        title: t('navFlashcards'),
                        target: { destination: 'flashcards' },
                      })
                    }
                  >
                    <FileText size={14} aria-hidden="true" />
                    <span>{sourceTitle}</span>
                  </button>
                </div>

                <div className="flashcard-card__face">
                  <div className="flashcard-card__face-label">{t('flashcardsQuestionLabel')}</div>
                  <div
                    className="flashcard-card__text voice-reading"
                    data-testid="flashcard-front"
                  >
                    {activeCard.occlusion ? (
                      <>
                        {activeCard.occlusion.caption ? (
                          <InlineMarkdown
                            text={activeCard.occlusion.caption}
                            onOpenLink={openCardLink}
                            resolveAssetUrl={resolveCardAssetUrl}
                          />
                        ) : null}
                        <OcclusionPicture
                          occlusion={activeCard.occlusion}
                          src={resolveCardAssetUrl(occlusionImageTarget(activeCard.occlusion.image))}
                          revealed={flipped}
                        />
                      </>
                    ) : (
                      <InlineMarkdown
                        text={activeCard.front}
                        onOpenLink={openCardLink}
                        resolveAssetUrl={resolveCardAssetUrl}
                      />
                    )}
                  </div>
                </div>

                {!flipped && typeAnswerEnabled ? (
                  <div className="flashcard-typed">
                    {isMultilineAnswer ? (
                      <textarea
                        ref={(el) => {
                          typedInputRef.current = el;
                        }}
                        rows={3}
                        className="b-field voice-reading flashcard-typed__field"
                        data-testid="flashcard-typed-input"
                        placeholder={t('flashcardsTypedPlaceholder')}
                        autoComplete="off"
                        autoCapitalize="off"
                        spellCheck={false}
                        value={typedAnswer}
                        onChange={(e) => setTypedAnswer(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                            e.preventDefault();
                            handleCheckTyped();
                          } else if (e.key === 'Escape') {
                            e.preventDefault();
                            handleDontKnow();
                          }
                        }}
                      />
                    ) : (
                      <input
                        ref={(el) => {
                          typedInputRef.current = el;
                        }}
                        type="text"
                        className="b-field voice-reading flashcard-typed__field"
                        data-testid="flashcard-typed-input"
                        placeholder={t('flashcardsTypedPlaceholder')}
                        autoComplete="off"
                        autoCapitalize="off"
                        spellCheck={false}
                        value={typedAnswer}
                        onChange={(e) => setTypedAnswer(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            handleCheckTyped();
                          } else if (e.key === 'Escape') {
                            e.preventDefault();
                            handleDontKnow();
                          }
                        }}
                      />
                    )}
                    <span className="flashcard-typed__hint">
                      {isMultilineAnswer
                        ? t('flashcardsTypedHintMultiline')
                        : t('flashcardsTypedHint')}
                    </span>
                  </div>
                ) : null}

                {flipped ? (
                  <div className="flashcard-card__answer" data-testid="flashcard-back">
                    <div className="sheet-divider" />

                    {compare ? (
                      <div
                        className={`flashcard-compare ${compare.exact ? 'flashcard-compare--exact' : ''}`.trim()}
                        data-testid="flashcard-compare"
                        aria-live="polite"
                      >
                        {compare.exact ? (
                          <div className="suite-inline-row" data-testid="flashcard-compare-exact">
                            <Badge kind="success">
                              <Check size={12} aria-hidden="true" /> {t('flashcardsCompareExact')}
                            </Badge>
                            <span className="voice-reading">{submittedTyped}</span>
                          </div>
                        ) : (
                          <>
                            <div className="flashcard-compare__row">
                              <span className="flashcard-compare__label">
                                {t('flashcardsCompareYours')}
                              </span>
                              <div
                                className="flashcard-compare__value voice-reading"
                                data-testid="flashcard-compare-typed"
                              >
                                {mergeDiffTokens(compare.typedTokens).map((tok, i) =>
                                  tok.kind === 'del' ? (
                                    <del key={i} className="flashcard-compare__del">
                                      {tok.text}
                                    </del>
                                  ) : (
                                    <span key={i}>{tok.text}</span>
                                  ),
                                )}
                              </div>
                            </div>
                            <div className="flashcard-compare__row">
                              <span className="flashcard-compare__label">
                                {t('flashcardsCompareExpected')}
                              </span>
                              <div
                                className="flashcard-compare__value voice-reading"
                                data-testid="flashcard-compare-expected"
                              >
                                {mergeDiffTokens(compare.expectedTokens).map((tok, i) =>
                                  tok.kind === 'ins' ? (
                                    <ins key={i} className="flashcard-compare__ins">
                                      {tok.text}
                                    </ins>
                                  ) : (
                                    <span key={i}>{tok.text}</span>
                                  ),
                                )}
                              </div>
                            </div>
                            <div
                              className="flashcard-compare__score"
                              data-testid="flashcard-compare-score"
                            >
                              {t('flashcardsCompareScore', { percent: compare.percent })}
                            </div>
                          </>
                        )}
                      </div>
                    ) : null}

                    <div className="flashcard-card__face">
                      <div className="flashcard-card__face-label">
                        {t('flashcardsAnswerLabel')}
                      </div>
                      <div className="flashcard-card__text voice-reading">
                        <InlineMarkdown
                          text={activeCard.back}
                          onOpenLink={openCardLink}
                          resolveAssetUrl={resolveCardAssetUrl}
                        />
                      </div>
                    </div>
                  </div>
                ) : null}
              </div>

              {!flipped ? (
                typeAnswerEnabled ? (
                  <div className="flashcard-actions">
                    <Button
                      variant="primary"
                      data-testid="flashcard-check-btn"
                      onClick={handleCheckTyped}
                    >
                      <span>{t('flashcardsCheck')}</span>
                      {!isPhone ? <Kbd>Enter</Kbd> : null}
                    </Button>
                    <Button
                      variant="ghost"
                      data-testid="flashcard-skip-btn"
                      onClick={handleDontKnow}
                    >
                      {t('flashcardsDontKnow')}
                    </Button>
                  </div>
                ) : (
                  <div className="flashcard-actions">
                    <Button variant="primary" onClick={() => setFlippedCardId(activeCard.id)}>
                      <span>{t('flashcardsShowAnswer')}</span>
                      {!isPhone ? <Kbd>Space</Kbd> : null}
                    </Button>
                    {!isPhone ? (
                      <span className="flashcard-hint">{t('flashcardsFlipHint')}</span>
                    ) : null}
                  </div>
                )
              ) : (
                <div className="flashcard-ratings" role="group" aria-label={t('navFlashcards')}>
                  {ratingOptions.map((opt, idx) => (
                    <button
                      key={opt.rating}
                      ref={idx === 0 ? firstRateBtnRef : undefined}
                      type="button"
                      disabled={isSubmittingCurrent}
                      className={`flashcard-rate-btn flashcard-rate-btn--${opt.tone}`}
                      data-rating={opt.rating}
                      data-testid={`flashcard-rate-${opt.rating}`}
                      onClick={() => void handleRate(opt.rating)}
                    >
                      <span className="flashcard-rate-btn__top">
                        {!isPhone ? <Kbd>{opt.rating}</Kbd> : null}
                        <span className="flashcard-rate-btn__label">{opt.label}</span>
                      </span>
                      <span
                        className="voice-meta flashcard-rate-btn__interval"
                        data-testid={`flashcard-interval-${opt.rating}`}
                      >
                        {formatInterval(activeCard.intervalPreviews?.[opt.rating - 1])}
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </section>
          )}
        </div>
      ) : activeTab === 'pictures' ? (
        <div role="tabpanel" aria-label={t('flashcardsTabPictures')} data-testid="flashcards-pictures">
          {editing ? (
            <>
              <Button
                variant="ghost"
                size="sm"
                icon={<ArrowLeft size={14} />}
                data-testid="occlusion-back"
                onClick={() => setEditing(null)}
              >
                {t('flashcardsOcclusionBack')}
              </Button>
              <OcclusionEditor
                key={`${editing.pageId}:${editing.imageLine}:${editing.image}`}
                image={editing.image}
                src={resolveCardAssetUrl(occlusionImageTarget(editing.image))}
                masks={editing.masks}
                onSave={(masks) => saveMasks(editing, masks)}
                onClose={() => setEditing(null)}
              />
            </>
          ) : (
            <section className="occlusion-pictures">
              <h2 className="flashcards-empty__title">{t('flashcardsPicturesTitle')}</h2>
              <p className="flashcards-empty__desc">{t('flashcardsPicturesDesc')}</p>
              {pictures && pictures.length === 0 ? (
                <div className="flashcards-empty" data-testid="occlusion-pictures-empty">
                  <ImageIcon size={32} className="flashcards-empty__icon" aria-hidden="true" />
                  <h3 className="flashcards-empty__title">{t('flashcardsPicturesEmptyTitle')}</h3>
                  <p className="flashcards-empty__desc">{t('flashcardsPicturesEmptyDesc')}</p>
                </div>
              ) : (
                <ul className="occlusion-pictures__list" data-testid="occlusion-pictures-list">
                  {(pictures ?? []).map((pic) => {
                    const url = resolveCardAssetUrl(occlusionImageTarget(pic.image));
                    return (
                      <li key={`${pic.pageId}:${pic.imageLine}:${pic.image}`}>
                        <button
                          type="button"
                          className="occlusion-pictures__item"
                          data-testid="occlusion-picture"
                          onClick={() =>
                            setEditing({
                              pageId: pic.pageId,
                              image: pic.image,
                              imageLine: pic.imageLine,
                              masks: pic.masks,
                            })
                          }
                        >
                          <span className="occlusion-pictures__thumb" aria-hidden="true">
                            {url ? <img src={url} alt="" draggable={false} /> : <ImageIcon size={18} />}
                          </span>
                          <span className="occlusion-pictures__text">
                            <span className="occlusion-pictures__name">{pic.image}</span>
                            <span className="voice-meta">
                              {pageTitleMap.get(pic.pageId) ?? pic.pageId}
                            </span>
                          </span>
                          <span className="voice-meta occlusion-pictures__count">
                            {t('flashcardsPicturesMasks', { count: pic.masks.length })}
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </section>
          )}
        </div>
      ) : (
        <div
          className="flashcards-stats"
          data-testid="flashcards-stats"
          role="tabpanel"
          aria-label={t('flashcardsTabStats')}
        >
          <div className="suite-kpi-strip">
            <div className="suite-kpi">
              <span className="suite-kpi__label">{t('flashcardsKpiRetention')}</span>
              <span className="suite-kpi__value voice-meta" data-testid="flashcards-kpi-retention">
                {Math.round(stats?.retention30dPct ?? 0)}%
              </span>
            </div>
            <div className="suite-kpi">
              <span className="suite-kpi__label">{t('flashcardsKpiTotal')}</span>
              <span className="suite-kpi__value voice-meta" data-testid="flashcards-kpi-total">
                {stats?.totalCards ?? cards.length}
              </span>
            </div>
            <div className="suite-kpi">
              <span className="suite-kpi__label">{t('flashcardsKpiToday')}</span>
              <span className="suite-kpi__value voice-meta" data-testid="flashcards-kpi-today">
                {stats?.reviewedToday ?? reviewedToday}
              </span>
            </div>
            <div className="suite-kpi">
              <span className="suite-kpi__label">{t('flashcardsKpiStreak')}</span>
              <span className="suite-kpi__value voice-meta" data-testid="flashcards-kpi-streak">
                {t('habitsStreakDays', { count: stats?.streakDays ?? 0 })}
              </span>
            </div>
          </div>

          {activityTotals.total === 0 && forecastMax === 0 ? (
            <div className="flashcards-chart-card" data-testid="flashcards-stats-empty">
              <p className="settings-field-desc">{t('flashcardsStatsEmpty')}</p>
            </div>
          ) : (
            <>
              <section className="flashcards-chart-card">
                <h2 className="suite-section-title">{t('flashcardsChartActivity')}</h2>
                <div className="flashcards-chart__legend">
                  <span className="flashcards-chart__legend-item">
                    <span className="flashcards-chart__swatch flashcards-chart__seg--again" />
                    {t('flashcardsRateAgain')} ({activityTotals.again})
                  </span>
                  <span className="flashcards-chart__legend-item">
                    <span className="flashcards-chart__swatch flashcards-chart__seg--hard" />
                    {t('flashcardsRateHard')} ({activityTotals.hard})
                  </span>
                  <span className="flashcards-chart__legend-item">
                    <span className="flashcards-chart__swatch flashcards-chart__seg--good" />
                    {t('flashcardsRateGood')} ({activityTotals.good})
                  </span>
                  <span className="flashcards-chart__legend-item">
                    <span className="flashcards-chart__swatch flashcards-chart__seg--easy" />
                    {t('flashcardsRateEasy')} ({activityTotals.easy})
                  </span>
                </div>
                <svg
                  className="flashcards-chart"
                  data-testid="flashcards-activity-chart"
                  viewBox="0 0 560 160"
                  width="100%"
                  height="160"
                  role="img"
                  aria-label={t('flashcardsChartActivity')}
                >
                  {activityDays.map((day, idx) => {
                    const colW = 560 / Math.max(1, activityDays.length);
                    const barW = Math.max(12, colW - 10);
                    const x = idx * colW + (colW - barW) / 2;
                    const maxH = 124;
                    const denom = Math.max(1, activityTotals.maxDay);
                    const segs: Array<{ cls: string; count: number }> = [
                      { cls: 'flashcards-chart__seg--again', count: day.again },
                      { cls: 'flashcards-chart__seg--hard', count: day.hard },
                      { cls: 'flashcards-chart__seg--good', count: day.good },
                      { cls: 'flashcards-chart__seg--easy', count: day.easy },
                    ];
                    let cursorY = 132;
                    const aria = t('flashcardsChartActivityBarAria', {
                      date: day.date,
                      again: day.again,
                      hard: day.hard,
                      good: day.good,
                      easy: day.easy,
                    });
                    return (
                      <g
                        key={day.date}
                        tabIndex={0}
                        className="flashcards-chart__bar"
                        data-testid={`flashcards-activity-bar-${day.date}`}
                        aria-label={aria}
                      >
                        <title>{aria}</title>
                        {segs.map((seg) => {
                          if (seg.count <= 0) return null;
                          const h = Math.max(3, (seg.count / denom) * maxH);
                          cursorY -= h;
                          const y = cursorY;
                          cursorY -= 2;
                          return (
                            <rect
                              key={seg.cls}
                              x={x}
                              y={Math.max(4, y)}
                              width={barW}
                              height={h}
                              rx={2}
                              className={seg.cls}
                            />
                          );
                        })}
                        {idx % 2 === 0 || idx === activityDays.length - 1 ? (
                          <text
                            x={x + barW / 2}
                            y={152}
                            textAnchor="middle"
                            fontSize="10"
                            fill="currentColor"
                            opacity={idx === activityDays.length - 1 ? 1 : 0.6}
                          >
                            {day.date.slice(5)}
                          </text>
                        ) : null}
                      </g>
                    );
                  })}
                </svg>
                <table className="sr-only">
                  <caption>{t('flashcardsChartActivity')}</caption>
                  <tbody>
                    {activityDays.map((day) => (
                      <tr key={day.date}>
                        <th>{day.date}</th>
                        <td>{day.again}</td>
                        <td>{day.hard}</td>
                        <td>{day.good}</td>
                        <td>{day.easy}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </section>

              <section className="flashcards-chart-card">
                <h2 className="suite-section-title">{t('flashcardsChartForecast')}</h2>
                <svg
                  className="flashcards-chart"
                  data-testid="flashcards-forecast-chart"
                  viewBox="0 0 560 120"
                  width="100%"
                  height="120"
                  role="img"
                  aria-label={t('flashcardsChartForecast')}
                >
                  {forecastDays.map((day, idx) => {
                    const colW = 560 / Math.max(1, forecastDays.length);
                    const barW = Math.max(18, colW - 22);
                    const x = idx * colW + (colW - barW) / 2;
                    const maxH = 76;
                    const denom = Math.max(1, forecastMax);
                    const h = day.count > 0 ? Math.max(4, (day.count / denom) * maxH) : 2;
                    const y = 94 - h;
                    const aria = tp('flashcardsChartForecastBarAria', day.count, { date: day.date });
                    return (
                      <g
                        key={day.date}
                        tabIndex={0}
                        data-testid={`flashcards-forecast-bar-${idx}`}
                        aria-label={aria}
                      >
                        <title>{aria}</title>
                        <rect
                          x={x}
                          y={y}
                          width={barW}
                          height={h}
                          rx={3}
                          className={
                            idx === 0
                              ? 'flashcards-forecast__bar flashcards-forecast__bar--today'
                              : 'flashcards-forecast__bar'
                          }
                        />
                        <text
                          x={x + barW / 2}
                          y={Math.max(12, y - 5)}
                          textAnchor="middle"
                          fontSize="10"
                          fill="currentColor"
                        >
                          {day.count}
                        </text>
                        <text
                          x={x + barW / 2}
                          y={112}
                          textAnchor="middle"
                          fontSize="10"
                          fill="currentColor"
                          opacity={idx === 0 ? 1 : 0.6}
                        >
                          {day.date.slice(5)}
                        </text>
                      </g>
                    );
                  })}
                </svg>
                <table className="sr-only">
                  <caption>{t('flashcardsChartForecast')}</caption>
                  <tbody>
                    {forecastDays.map((day) => (
                      <tr key={day.date}>
                        <th>{day.date}</th>
                        <td>{day.count}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </section>
            </>
          )}

          <section className="fsrs-card" data-testid="fsrs-card">
            <h2 className="suite-section-title">{t('fsrsCardTitle')}</h2>
            <div className="fsrs-card__status" data-testid="fsrs-card-status">
              <Badge kind={fsrsCustom ? 'success' : 'neutral'}>
                {fsrsCustom ? t('fsrsStatusFitted') : t('fsrsStatusDefault')}
              </Badge>
              <span className="voice-meta" data-testid="fsrs-card-progress">
                {fsrsCanFit
                  ? tp('fsrsReady', fsrsLogged)
                  : t('fsrsProgress', { count: fsrsLogged, needed: fsrsNeeded })}
              </span>
            </div>
            <div className="fsrs-card__progress">
              <div className="suite-meter" aria-hidden="true">
                <div
                  className={`suite-meter__fill ${fsrsCanFit ? 'suite-meter__fill--success' : ''}`.trim()}
                  style={{ width: `${fsrsProgressPct}%` }}
                />
              </div>
              {!fsrsCanFit ? (
                <span className="settings-field-desc">
                  {t('fsrsMissingHint', { missing: Math.max(0, fsrsNeeded - fsrsLogged) })}
                </span>
              ) : null}
            </div>
            <div>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="fsrs-card-optimize-btn"
                disabled={!fsrsCanFit}
                title={
                  !fsrsCanFit
                    ? t('fsrsMissingHint', { missing: Math.max(0, fsrsNeeded - fsrsLogged) })
                    : undefined
                }
                icon={<Sparkles size={14} />}
                onClick={() => {
                  setSettingsFocusFsrs(true);
                  setSettingsOpen(true);
                }}
              >
                {t('fsrsOptimizeBtn')}
              </Button>
            </div>
          </section>
        </div>
      )}

      <FlashcardsSettingsModal
        open={settingsOpen}
        focusFsrs={settingsFocusFsrs}
        settings={settings}
        stats={stats}
        onClose={() => setSettingsOpen(false)}
        onSaveSettings={saveFlashcardsSettings}
        onFitFsrs={fitFlashcardsFsrs}
      />
    </div>
  );
}
