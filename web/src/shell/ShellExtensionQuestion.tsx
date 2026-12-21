import { Minus, Plus, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Kbd, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function ShellExtensionQuestion() {
  const { t } = useI18n();
  const question = useAppStore((s) => s.extensionQuestion);
  const answerExtensionQuestion = useAppStore((s) => s.answerExtensionQuestion);
  const closeExtensionQuestion = useAppStore((s) => s.closeExtensionQuestion);

  const [askText, setAskText] = useState('');
  const [activeOptionIdx, setActiveOptionIdx] = useState(0);
  const [formState, setFormState] = useState<Record<string, string | number>>({});

  const rootRef = useRef<HTMLDivElement | null>(null);
  const askInputRef = useRef<HTMLInputElement | null>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const activeOptionIdxRef = useRef(activeOptionIdx);
  activeOptionIdxRef.current = activeOptionIdx;

  useEffect(() => {
    if (!question) return;
    setAskText((question as { defaultValue?: string }).defaultValue ?? '');
    setActiveOptionIdx(0);
    const initial: Record<string, string | number> = {};
    for (const f of question.fields) {
      initial[f.key] = f.kind === 'number' ? f.numberValue : f.textValue;
    }
    setFormState(initial);
    if (question.kind === 'ask') {
      askInputRef.current?.focus();
      window.setTimeout(() => askInputRef.current?.focus(), 20);
    } else if (question.kind === 'choose') {
      const firstOption = optionRefs.current[0];
      if (firstOption) {
        firstOption.focus();
      } else {
        rootRef.current?.focus();
      }
    }
  }, [question]);

  const submitAsk = () => {
    void answerExtensionQuestion({ text: askText }).catch(() => {});
  };

  const submitChoice = (opt: string) => {
    void answerExtensionQuestion({ choice: opt }).catch(() => {});
  };

  const submitChoiceRef = useRef(submitChoice);
  submitChoiceRef.current = submitChoice;

  const submitForm = () => {
    void answerExtensionQuestion({ formValues: formState }).catch(() => {});
  };

  useEffect(() => {
    if (!question || question.kind !== 'choose' || question.options.length === 0) return;
    const dialog = rootRef.current?.closest<HTMLElement>('[role="dialog"]') ?? rootRef.current;
    if (!dialog) return;

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
      const len = question.options.length;
      if (len === 0) return;

      if (e.key === 'ArrowDown') {
        e.preventDefault();
        const next = (activeOptionIdxRef.current + 1) % len;
        activeOptionIdxRef.current = next;
        setActiveOptionIdx(next);
        optionRefs.current[next]?.focus();
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        const next = (activeOptionIdxRef.current - 1 + len) % len;
        activeOptionIdxRef.current = next;
        setActiveOptionIdx(next);
        optionRefs.current[next]?.focus();
      } else if (e.key === 'Enter') {
        const targetEl = e.target instanceof HTMLElement ? e.target : null;
        if (targetEl?.closest('button:not(.m9b-choice)')) {
          return;
        }
        const focusedChoice = targetEl?.closest<HTMLElement>('.m9b-choice');
        const parsedIdx =
          focusedChoice?.dataset.optionIndex !== undefined
            ? Number.parseInt(focusedChoice.dataset.optionIndex, 10)
            : Number.NaN;
        const idx = Number.isNaN(parsedIdx) ? activeOptionIdxRef.current : parsedIdx;
        e.preventDefault();
        const picked = question.options[idx];
        if (picked !== undefined) {
          submitChoiceRef.current(picked);
        }
      } else if (/^[1-9]$/.test(e.key)) {
        const idx = Number.parseInt(e.key, 10) - 1;
        if (idx < len) {
          e.preventDefault();
          submitChoiceRef.current(question.options[idx]!);
        }
      }
    };

    dialog.addEventListener('keydown', onKeyDown);
    return () => dialog.removeEventListener('keydown', onKeyDown);
  }, [question]);

  if (!question) return null;

  const stepNumber = (
    key: string,
    delta: number,
    min?: number,
    max?: number,
  ) => {
    setFormState((prev) => {
      const cur = Number(prev[key] ?? 0);
      let next = Math.round((cur + delta) * 1000) / 1000;
      if (min !== undefined) next = Math.max(min, next);
      if (max !== undefined) next = Math.min(max, next);
      return { ...prev, [key]: next };
    });
  };

  return (
    <Modal
      open
      onClose={closeExtensionQuestion}
      ariaLabel={question.title}
      className="m9b-question"
    >
      <div
        ref={rootRef}
        tabIndex={-1}
        data-testid="ext-question"
        data-kind={question.kind}
      >
        <div className="b-modal-header">
          <div>
            <h2 className="b-modal-title">{question.title}</h2>
            <p className="m9b-dialog-sub">
              {t('extQuestionAskedBy', {
                name: question.extensionTitle || question.extensionId,
              })}
            </p>
          </div>
          <Button
            variant="icon"
            size="sm"
            aria-label={t('commonCancel')}
            onClick={closeExtensionQuestion}
          >
            <X size={16} />
          </Button>
        </div>

        <div className="m9b-dialog-body">
          {question.details ? (
            <pre
              className="m9b-quote"
              aria-label={t('extQuestionDetailsAria')}
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
              tabIndex={0}
              data-testid="ext-question-details"
            >
              {question.details}
            </pre>
          ) : null}

          {question.kind === 'ask' ? (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                submitAsk();
              }}
            >
              <input
                ref={askInputRef}
                className="b-field"
                type="text"
                value={askText}
                placeholder={question.placeholder}
                onChange={(e) => setAskText(e.target.value)}
                data-testid="ext-question-input"
              />
            </form>
          ) : null}

          {question.kind === 'choose' ? (
            question.options.length === 0 ? (
              <p className="sp-hint">{t('extQuestionNoOptions')}</p>
            ) : (
              <div
                className="m9b-choices"
                role="listbox"
                aria-label={t('extQuestionOptionsAria')}
              >
                {question.options.map((opt, idx) => (
                  <button
                    key={`${idx}-${opt}`}
                    ref={(el) => {
                      optionRefs.current[idx] = el;
                    }}
                    type="button"
                    role="option"
                    aria-selected={activeOptionIdx === idx}
                    className="m9b-choice"
                    data-option-index={idx}
                    onFocus={() => {
                      activeOptionIdxRef.current = idx;
                      setActiveOptionIdx(idx);
                    }}
                    onMouseEnter={() => {
                      activeOptionIdxRef.current = idx;
                      setActiveOptionIdx(idx);
                    }}
                    onClick={() => submitChoice(opt)}
                    data-testid={`ext-question-option-${idx}`}
                  >
                    {idx < 9 ? (
                      <span className="m9b-choice__key">
                        <Kbd>{String(idx + 1)}</Kbd>
                      </span>
                    ) : null}
                    <span className="m9b-choice__text">{opt}</span>
                  </button>
                ))}
              </div>
            )
          ) : null}

          {question.kind === 'form' ? (
            <form
              className="m9b-form-stack"
              onSubmit={(e) => {
                e.preventDefault();
                submitForm();
              }}
            >
              {question.fields.map((field) =>
                field.kind === 'text' ? (
                  <div key={field.key} className="m9b-field">
                    <label className="m9b-field__label">{field.label}</label>
                    <input
                      className="b-field"
                      type="text"
                      value={String(formState[field.key] ?? '')}
                      placeholder={field.placeholder}
                      onChange={(e) =>
                        setFormState((prev) => ({ ...prev, [field.key]: e.target.value }))
                      }
                      data-testid={`ext-question-field-${field.key}`}
                    />
                  </div>
                ) : (
                  <div key={field.key} className="m9b-stepper-row">
                    <span className="m9b-stepper-row__label">{field.label}</span>
                    <div className="m9b-stepper">
                      <button
                        type="button"
                        className="m9b-stepper__btn"
                        aria-label={t('extQuestionDecrease', { label: field.label })}
                        onClick={() =>
                          stepNumber(field.key, -(field.step || 1), field.min, field.max)
                        }
                        data-testid={`ext-question-dec-${field.key}`}
                      >
                        <Minus size={14} />
                      </button>
                      <input
                        className="b-field m9b-stepper__input"
                        type="text"
                        inputMode="decimal"
                        role="spinbutton"
                        aria-label={field.label}
                        aria-valuemin={field.min}
                        aria-valuemax={field.max}
                        aria-valuenow={Number(formState[field.key] ?? field.numberValue)}
                        value={String(formState[field.key] ?? field.numberValue)}
                        onChange={(e) => {
                          const parsed = Number.parseFloat(e.target.value.replace(',', '.'));
                          setFormState((prev) => ({
                            ...prev,
                            [field.key]: Number.isNaN(parsed) ? 0 : parsed,
                          }));
                        }}
                        onKeyDown={(e) => {
                          const step = field.step || 1;
                          if (e.key === 'ArrowUp') {
                            e.preventDefault();
                            stepNumber(field.key, step, field.min, field.max);
                          } else if (e.key === 'ArrowDown') {
                            e.preventDefault();
                            stepNumber(field.key, -step, field.min, field.max);
                          } else if (e.key === 'PageUp') {
                            e.preventDefault();
                            stepNumber(field.key, step * 10, field.min, field.max);
                          } else if (e.key === 'PageDown') {
                            e.preventDefault();
                            stepNumber(field.key, -step * 10, field.min, field.max);
                          }
                        }}
                        data-testid={`ext-question-field-${field.key}`}
                      />
                      {field.unit ? (
                        <span className="m9b-stepper__unit">{field.unit}</span>
                      ) : null}
                      <button
                        type="button"
                        className="m9b-stepper__btn"
                        aria-label={t('extQuestionIncrease', { label: field.label })}
                        onClick={() =>
                          stepNumber(field.key, field.step || 1, field.min, field.max)
                        }
                        data-testid={`ext-question-inc-${field.key}`}
                      >
                        <Plus size={14} />
                      </button>
                    </div>
                  </div>
                ),
              )}
            </form>
          ) : null}
        </div>

        <div className="m9b-modal-foot m9b-modal-foot--split">
          <span className="m9b-actions__spacer" />
          <Button
            variant="ghost"
            size="sm"
            onClick={closeExtensionQuestion}
            data-testid="ext-question-cancel"
          >
            {t('commonCancel')}
          </Button>
          {question.kind !== 'choose' ? (
            <Button
              variant="primary"
              size="sm"
              onClick={question.kind === 'form' ? submitForm : submitAsk}
              data-testid="ext-question-ok"
            >
              {question.kind === 'form' ? t('commonSave') : t('extQuestionOk')}
            </Button>
          ) : null}
        </div>
      </div>
    </Modal>
  );
}
