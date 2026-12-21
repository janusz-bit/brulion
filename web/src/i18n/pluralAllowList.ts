import type { PluralKey } from './index';

/**
 * Reviewed exceptions to the plural checks of `pluralCoverage.test.ts`. Both lists are typed by
 * the dictionary's keys, so renaming or deleting a key breaks the build until its entry is
 * dealt with, and the test fails on an entry the detector no longer needs ("remove the entry").
 * Every entry says why the exception is right (at least 15 characters).
 */

/**
 * Count strings (`<base>One` / `<base>Few` / `<base>Many`) whose three Polish forms are the same
 * although a noun follows the number: the noun is the same word for every count.
 */
export const IDENTICAL_POLISH_FORMS: Partial<Record<PluralKey, string>> = {
  settingsBackupsKeep:
    'Genitive after "do": "do 1 kopii", "do 2 kopii" and "do 5 kopii" are all spelled "kopii".',
};
