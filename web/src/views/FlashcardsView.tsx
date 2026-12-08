import { CheckCircle2, FileText, Layers, RotateCcw } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Badge, Button, Chip, Kbd } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { FlashcardRating } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function previewIntervalDays(currentIntervalDays: number, rating: FlashcardRating): number {
  const base = Math.max(1, currentIntervalDays);
  switch (rating) {
    case 1:
      return 1;
    case 2:
      return Math.max(2, Math.round(base * 1.3));
    case 3:
      return Math.max(3, Math.round(base * 2.5));
    case 4:
      return Math.max(6, Math.round(base * 4));
  }
}

export function FlashcardsView() {
  const { t } = useI18n();
  const cards = useAppStore((s) => s.flashcards);
  const dueCount = useAppStore((s) => s.flashcardsDueCount);
  const reviewedToday = useAppStore((s) => s.flashcardsReviewedToday);
  const tree = useAppStore((s) => s.tree);
  const paletteOpen = useAppStore((s) => s.paletteOpen);
  const switcherOpen = useAppStore((s) => s.switcherOpen);
  const shortcutsOpen = useAppStore((s) => s.shortcutsOpen);
  const conflictModalOpen = useAppStore((s) => s.conflictModalOpen);
  const reviewFlashcard = useAppStore((s) => s.reviewFlashcard);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);

  const [selectedDeck, setSelectedDeck] = useState<string>('all');
  const [flippedCardId, setFlippedCardId] = useState<string | null>(null);
  const [submittingCardId, setSubmittingCardId] = useState<string | null>(null);

  const decks = useMemo(() => {
    const counts = new Map<string, number>();
    for (const card of cards) {
      counts.set(card.deck, (counts.get(card.deck) ?? 0) + 1);
    }
    return Array.from(counts.entries()).map(([name, count]) => ({ name, count }));
  }, [cards]);

  const visibleCards = useMemo(
    () => (selectedDeck === 'all' ? cards : cards.filter((c) => c.deck === selectedDeck)),
    [cards, selectedDeck],
  );

  const activeCard = visibleCards[0] ?? null;
  const flipped = activeCard !== null && flippedCardId === activeCard.id;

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

  const handleRate = useCallback(
    async (rating: FlashcardRating) => {
      if (!activeCard || submittingCardId === activeCard.id) return;
      const cardId = activeCard.id;
      setSubmittingCardId(cardId);
      try {
        await reviewFlashcard(cardId, rating);
      } finally {
        setSubmittingCardId((prev) => (prev === cardId ? null : prev));
      }
    },
    [activeCard, submittingCardId, reviewFlashcard],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        !activeCard ||
        isSubmittingCurrent ||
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
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }

      if (!flipped && (event.key === ' ' || event.key === 'Enter')) {
        if (target?.closest('button, a') && !target.closest('[data-testid="flashcard-stage"]')) {
          return;
        }
        event.preventDefault();
        setFlippedCardId(activeCard.id);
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
    activeCard,
    flipped,
    isSubmittingCurrent,
    paletteOpen,
    switcherOpen,
    shortcutsOpen,
    conflictModalOpen,
    handleRate,
  ]);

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

  return (
    <div className="view-container" data-testid="flashcards-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navFlashcards')}</h1>
          <p className="view-subtitle">{t('flashcardsSubtitle')}</p>
        </div>
        <span className="voice-meta view-count-summary" data-testid="flashcards-summary">
          {t('flashcardsDueSummary', { due: dueCount, reviewed: reviewedToday })}
        </span>
      </header>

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

      <div className="filter-row" role="group" aria-label={t('flashcardsDeckAll')}>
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
            key={deck.name}
            kind="tag"
            active={selectedDeck === deck.name}
            onClick={() => setSelectedDeck(deck.name)}
          >
            {deck.name} <span className="voice-meta">{deck.count}</span>
          </Chip>
        ))}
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
              <Button variant="secondary" onClick={() => void navigate({ destination: 'journal' })}>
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
                <Badge>{t('flashcardsReps', { count: activeCard.reps })}</Badge>
                <Badge>{t('flashcardsIntervalDays', { count: activeCard.intervalDays })}</Badge>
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
              <div className="flashcard-card__text voice-reading" data-testid="flashcard-front">
                {activeCard.front}
              </div>
            </div>

            {flipped ? (
              <div className="flashcard-card__answer" data-testid="flashcard-back">
                <div className="sheet-divider" />
                <div className="flashcard-card__face">
                  <div className="flashcard-card__face-label">{t('flashcardsAnswerLabel')}</div>
                  <div className="flashcard-card__text voice-reading">{activeCard.back}</div>
                </div>
              </div>
            ) : null}
          </div>

          {!flipped ? (
            <div className="flashcard-actions">
              <Button variant="primary" onClick={() => setFlippedCardId(activeCard.id)}>
                <span>{t('flashcardsShowAnswer')}</span>
                <Kbd>Space</Kbd>
              </Button>
              <span className="flashcard-hint">{t('flashcardsFlipHint')}</span>
            </div>
          ) : (
            <div className="flashcard-ratings" role="group" aria-label={t('navFlashcards')}>
              {ratingOptions.map((opt) => (
                <button
                  key={opt.rating}
                  type="button"
                  disabled={isSubmittingCurrent}
                  className={`flashcard-rate-btn flashcard-rate-btn--${opt.tone}`}
                  data-rating={opt.rating}
                  onClick={() => void handleRate(opt.rating)}
                >
                  <span className="flashcard-rate-btn__top">
                    <Kbd>{opt.rating}</Kbd>
                    <span className="flashcard-rate-btn__label">{opt.label}</span>
                  </span>
                  <span className="voice-meta flashcard-rate-btn__interval">
                    {t('flashcardsIntervalDays', {
                      count: previewIntervalDays(activeCard.intervalDays, opt.rating),
                    })}
                  </span>
                </button>
              ))}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
