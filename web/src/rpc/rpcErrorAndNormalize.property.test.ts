import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import { normalizeRpcError, RpcCallError, rpcConflictOf } from './client';

const NUM_RUNS = Number(process.env.BRULION_FC_RUNS ?? 60);
const SEED = Number(process.env.BRULION_FC_SEED ?? 0x4252554c);
const FC_PARAMS = { numRuns: NUM_RUNS, seed: SEED } as const;

const polishAndPunctArb = fc.string({
  unit: fc.constantFrom(
    ...'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 _-./\\ąćęłńóśźżĄĆĘŁŃÓŚŹŻ#*`[](){}"\'\r\n:;,!?'.split(
      '',
    ),
  ),
  minLength: 0,
  maxLength: 48,
});

describe('normalizeRpcError & rpcConflictOf (fast-check)', () => {
  it('always returns a non-empty RpcCallError and never outputs "[object Object]"', async () => {
    await fc.assert(
      fc.property(
        fc.oneof(
          fc.anything(),
          polishAndPunctArb,
          fc.record({
            code: fc.option(polishAndPunctArb, { nil: undefined }),
            message: fc.option(polishAndPunctArb, { nil: undefined }),
            error: fc.option(polishAndPunctArb, { nil: undefined }),
          }),
          fc.constant(Object.create(null)),
          fc.constant(Symbol('błąd-żółć')),
          fc.constant(123456789012345678901234567890n),
        ),
        (raw) => {
          const err = normalizeRpcError(raw);
          expect(err).toBeInstanceOf(RpcCallError);
          expect(typeof err.message).toBe('string');
          expect(err.message.trim().length).toBeGreaterThan(0);
          expect(err.message).not.toBe('[object Object]');
          // Idempotent on normalized RpcCallError instances.
          expect(normalizeRpcError(err)).toBe(err);
        },
      ),
      FC_PARAMS,
    );
  });

  it('handles circular objects and throwing getters without throwing', async () => {
    await fc.assert(
      fc.property(polishAndPunctArb, (label) => {
        const circular: Record<string, unknown> = { tag: label };
        circular.self = circular;
        const fromCircular = normalizeRpcError(circular);
        expect(fromCircular).toBeInstanceOf(RpcCallError);
        expect(fromCircular.message.length).toBeGreaterThan(0);
        expect(fromCircular.message).not.toBe('[object Object]');

        const throwing = {};
        Object.defineProperty(throwing, 'message', {
          enumerable: true,
          get() {
            throw new Error(`getter-boom-${label}`);
          },
        });
        expect(() => normalizeRpcError(throwing)).not.toThrow();
      }),
      FC_PARAMS,
    );
  });

  it('round-trips JSON-encoded conflict errors with Polish UTF-8 content', async () => {
    await fc.assert(
      fc.property(polishAndPunctArb, polishAndPunctArb, polishAndPunctArb, (message, pageId, currentContent) => {
        const safeMessage = message.trim() || 'Konflikt zapisu';
        const payload = JSON.stringify({
          code: 'conflict',
          message: safeMessage,
          conflict: { pageId, currentContent },
        });
        const conflict = rpcConflictOf(payload);
        expect(conflict).toEqual({ pageId, currentContent });

        const nonConflict = JSON.stringify({
          code: 'locked',
          message: safeMessage,
          conflict: { pageId, currentContent },
        });
        expect(rpcConflictOf(nonConflict)).toBeNull();
      }),
      FC_PARAMS,
    );
  });
});
