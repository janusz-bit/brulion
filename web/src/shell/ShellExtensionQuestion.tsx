import { CircleAlert, Minus, Plus, X } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Button, Kbd, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionQuestionFieldDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { fieldFocusWanted } from './useViewport';

/** Gym set-form fields that accept whole numbers only (`gym_set_item.rs`). */
const GYM_WHOLE_NUMBER_KEYS = new Set(['reps', 'hold', 'minutes', 'seconds']);

/** A number as it is typed, with a decimal comma or point; `NaN` for any other text. */
function typedNumber(text: string): number {
  const plain = text.trim().replace(',', '.');
  return /^[+-]?(\d+\.?\d*|\.\d+)$/.test(plain) ? Number(plain) : Number.NaN;
}

/** What a field of the form holds when it opens. */
function initialText(field: ExtensionQuestionFieldDto): string {
  return field.kind === 'number' ? String(field.numberValue) : field.textValue;
}

export function ShellExtensionQuestion() {
  const { t, language } = useI18n();
  const question = useAppStore((s) => s.extensionQuestion);
  const answerExtensionQuestion = useAppStore((s) => s.answerExtensionQuestion);
  const closeExtensionQuestion = useAppStore((s) => s.closeExtensionQuestion);

  const [askText, setAskText] = useState('');
  const [activeOptionIdx, setActiveOptionIdx] = useState(0);
  // A number stays the text that was typed until the form is sent: `82,` is on its way to `82,5`.
  const [formState, setFormState] = useState<Record<string, string>>({});
  // Once a form was not sent for its numbers, each says what is wrong until it is right.
  const [formRefused, setFormRefused] = useState(false);
  // What was typed or chosen goes with its question. The next one has its own values from the first
  // time it is drawn: a value put in later would undo the selection of the first number (below).
  const [stateOf, setStateOf] = useState<typeof question>(null);
  if (question !== stateOf) {
    setStateOf(question);
    setAskText(question?.defaultValue ?? '');
    setActiveOptionIdx(0);
    setFormState(
      Object.fromEntries((question?.fields ?? []).map((f) => [f.key, initialText(f)])),
    );
    setFormRefused(false);
  }
  const formId = useId();
  const fieldRefs = useRef<Record<string, HTMLInputElement | null>>({});

  const rootRef = useRef<HTMLDivElement | null>(null);
  const askInputRef = useRef<HTMLInputElement | null>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const activeOptionIdxRef = useRef(activeOptionIdx);
  activeOptionIdxRef.current = activeOptionIdx;

  useEffect(() => {
    if (!question) return;
    let timer: number | undefined;
    if (question.kind === 'ask') {
      askInputRef.current?.focus();
      timer = window.setTimeout(() => askInputRef.current?.focus(), 20);
    } else if (question.kind === 'choose') {
      const firstOption = optionRefs.current[0];
      if (firstOption) {
        firstOption.focus();
      } else {
        rootRef.current?.focus();
      }
    } else if (question.kind === 'form') {
      const firstField = question.fields[0];
      const firstInput = firstField ? fieldRefs.current[firstField.key] : null;
      if (firstInput && fieldFocusWanted()) {
        const focusFirst = () => {
          firstInput.focus();
          // What is typed takes the place of the number.
          if (firstField?.kind === 'number') firstInput.select();
        };
        focusFirst();
        // Again if what opened the form took the focus back, but not from a field gone on to.
        timer = window.setTimeout(() => {
          if (!rootRef.current?.contains(document.activeElement)) focusFirst();
        }, 20);
      } else {
        rootRef.current?.focus();
      }
    }
    return () => {
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [question]);

  const submitAsk = () => {
    void answerExtensionQuestion({ text: askText }).catch(() => {});
  };

  const submitChoice = (opt: string) => {
    void answerExtensionQuestion({ choice: opt }).catch(() => {});
  };

  const submitChoiceRef = useRef(submitChoice);
  submitChoiceRef.current = submitChoice;

  const textOf = (field: ExtensionQuestionFieldDto) => formState[field.key] ?? initialText(field);

  const isWholeNumberField = (field: ExtensionQuestionFieldDto): boolean =>
    question?.extensionId === 'silownia' &&
    field.kind === 'number' &&
    GYM_WHOLE_NUMBER_KEYS.has(field.key);

  /** What is wrong with a number of the form; `null` when it can be sent. */
  const numberProblem = (field: ExtensionQuestionFieldDto): string | null => {
    const value = typedNumber(textOf(field));
    const { min, max } = field;
    if (Number.isNaN(value)) return t('typedPropInvalidNumber');
    if (isWholeNumberField(field) && !Number.isInteger(value)) return t('extQuestionWholeNumber');
    if ((min === undefined || value >= min) && (max === undefined || value <= max)) return null;
    const shown = (bound: number) => new Intl.NumberFormat(language).format(bound);
    if (min === undefined) return t('extQuestionMax', { max: shown(max!) });
    if (max === undefined) return t('extQuestionMin', { min: shown(min) });
    return t('extQuestionRange', { min: shown(min), max: shown(max) });
  };

  const submitForm = () => {
    const fields = question?.fields ?? [];
    const wrong = fields.find((f) => f.kind === 'number' && numberProblem(f) !== null);
    if (wrong) {
      setFormRefused(true);
      fieldRefs.current[wrong.key]?.focus();
      return;
    }
    const formValues = Object.fromEntries(
      fields.map((f) => [f.key, f.kind === 'number' ? typedNumber(textOf(f)) : textOf(f)]),
    );
    void answerExtensionQuestion({ formValues }).catch(() => {});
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
      const cur = typedNumber(prev[key] ?? '') || 0;
      let next = Math.round((cur + delta) * 1000) / 1000;
      if (min !== undefined) next = Math.max(min, next);
      if (max !== undefined) next = Math.min(max, next);
      return { ...prev, [key]: String(next) };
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
              {question.fields.map((field) => {
                if (field.kind === 'text') {
                  return (
                    <div key={field.key} className="m9b-field">
                      <label className="m9b-field__label">{field.label}</label>
                      <input
                        ref={(el) => {
                          fieldRefs.current[field.key] = el;
                        }}
                        className="b-field"
                        type="text"
                        value={textOf(field)}
                        placeholder={field.placeholder}
                        onChange={(e) =>
                          setFormState((prev) => ({ ...prev, [field.key]: e.target.value }))
                        }
                        data-testid={`ext-question-field-${field.key}`}
                      />
                    </div>
                  );
                }
                const value = typedNumber(textOf(field));
                const problem = formRefused ? numberProblem(field) : null;
                const problemId = `${formId}-${field.key}`;
                return (
                  <div key={field.key}>
                    <div className="m9b-stepper-row">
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
                          ref={(el) => {
                            fieldRefs.current[field.key] = el;
                          }}
                          className="b-field m9b-stepper__input"
                          type="text"
                          inputMode={isWholeNumberField(field) ? 'numeric' : 'decimal'}
                          role="spinbutton"
                          aria-label={field.label}
                          aria-valuemin={field.min}
                          aria-valuemax={field.max}
                          aria-valuenow={Number.isNaN(value) ? undefined : value}
                          aria-invalid={problem ? true : undefined}
                          aria-describedby={problem ? problemId : undefined}
                          value={textOf(field)}
                          onChange={(e) =>
                            setFormState((prev) => ({ ...prev, [field.key]: e.target.value }))
                          }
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
                    {problem ? (
                      <p
                        id={problemId}
                        className="b-field-group__error"
                        role="alert"
                        data-testid={`ext-question-problem-${field.key}`}
                      >
                        <CircleAlert size={14} aria-hidden="true" />
                        <span>{problem}</span>
                      </p>
                    ) : null}
                  </div>
                );
              })}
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
