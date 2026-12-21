import { describe, expect, it } from 'vitest';
import { bareVmCommandId } from './extensionCommandId';

describe('bareVmCommandId', () => {
  it('strips the <extensionId>/ prefix', () => {
    expect(bareVmCommandId('silownia', 'silownia/log-workout')).toBe('log-workout');
  });

  it('keeps a bare id and another extension\'s prefix', () => {
    expect(bareVmCommandId('silownia', 'start')).toBe('start');
    expect(bareVmCommandId('silownia', 'nawyki/start')).toBe('nawyki/start');
    expect(bareVmCommandId('silownia', 'silownia')).toBe('silownia');
  });

  it('strips only one leading prefix and handles Polish ids', () => {
    expect(bareVmCommandId('ćwiczenia', 'ćwiczenia/ćwiczenia/żółć')).toBe('ćwiczenia/żółć');
  });
});
