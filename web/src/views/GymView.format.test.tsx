import { describe, expect, it } from 'vitest';
import { formatGymExerciseLine, type LocalSetRow } from './GymView';

const row = (weight: number, reps: number, done = false): LocalSetRow => ({ weight, reps, done });

/** Applies the same edit twice, as the view does on every set change. */
function editTwice(
  line: string,
  name: string,
  rows: LocalSetRow[],
  done = false,
): [string, string] {
  const once = formatGymExerciseLine(line, name, rows, 'kg', done);
  const twice = formatGymExerciseLine(once, name, rows, 'kg', done);
  return [once, twice];
}

describe('formatGymExerciseLine with tricky exercise names', () => {
  it('keeps a plain name with " — " and does not copy the old spec', () => {
    const [once, twice] = editTwice(
      '- [ ] Wyciskanie sztangi — ławka 60 kg × 8',
      'Wyciskanie sztangi — ławka',
      [row(62.5, 8)],
    );
    expect(once).toBe('- [ ] Wyciskanie sztangi — ławka 62.5 kg × 8');
    expect(twice).toBe(once);
  });

  it('keeps a wiki name with parentheses', () => {
    const [once, twice] = editTwice(
      '- [ ] [[Przysiad (bułgarski)]] 40 kg 3×10',
      'Przysiad (bułgarski)',
      [row(42.5, 10), row(42.5, 10), row(42.5, 10)],
    );
    expect(once).toBe('- [ ] [[Przysiad (bułgarski)]] 42.5 kg 3×10');
    expect(twice).toBe(once);
  });

  it.each([
    ['Wiosłowanie (hantel)', '- [ ] Wiosłowanie (hantel) 30 kg × 10'],
    ['Seria #1 — żółw', '- [ ] Seria #1 — żółw 20 kg × 5'],
    ['Martwy ciąg // sumo', '- [ ] Martwy ciąg // sumo 100 kg × 5'],
    ['Wznosy ^ bokiem', '- [ ] Wznosy ^ bokiem 8 kg × 12'],
  ])('keeps a plain name %s', (name, line) => {
    const [once, twice] = editTwice(line, name, [row(12.5, 6)]);
    expect(once).toBe(`- [ ] ${name} 12.5 kg × 6`);
    expect(twice).toBe(once);
  });

  it('keeps real trailing meta after a tricky name', () => {
    const [once, twice] = editTwice(
      '- [ ] Wyciskanie sztangi — ławka 60 kg × 8 — ciężka seria ✅ 2026-12-15 #siłownia',
      'Wyciskanie sztangi — ławka',
      [row(62.5, 8)],
    );
    expect(once).toBe(
      '- [ ] Wyciskanie sztangi — ławka 62.5 kg × 8 — ciężka seria ✅ 2026-12-15 #siłownia',
    );
    expect(twice).toBe(once);
  });

  it.each([
    ' ✅ 2026-12-15',
    ' ❌ 2026-12-15',
    ' 📅 2026-12-20',
    ' — notatka',
    ' // uwaga',
    ' (RPE 8)',
    ' #siłownia',
    ' ^blok-1',
  ])('keeps trailing meta %j verbatim', (meta) => {
    const [once, twice] = editTwice(`- [ ] [[Wyciskanie]] 60 kg × 8${meta}`, 'Wyciskanie', [
      row(65, 8),
    ]);
    expect(once).toBe(`- [ ] [[Wyciskanie]] 65 kg × 8${meta}`);
    expect(twice).toBe(once);
  });

  it('keeps a wiki alias and its target', () => {
    const [once, twice] = editTwice(
      '- [ ] [[Przysiad (tylny)|Przysiad — żółć]] 80 kg × 5 #nogi',
      'Przysiad (tylny)',
      [row(85, 5)],
    );
    expect(once).toBe('- [ ] [[Przysiad (tylny)|Przysiad — żółć]] 85 kg × 5 #nogi');
    expect(twice).toBe(once);
  });

  it('keeps the bullet, the indentation and the done mark', () => {
    const [once, twice] = editTwice(
      '    * [x] Ćwiczenie ąćęłńóśźż (wąski) 10 kg × 3',
      'Ćwiczenie ąćęłńóśźż (wąski)',
      [row(11, 3, true)],
      true,
    );
    expect(once).toBe('    * [x] Ćwiczenie ąćęłńóśźż (wąski) 11 kg × 3');
    expect(twice).toBe(once);
  });

  it('writes bodyweight sets and empty rows', () => {
    const line = '- [ ] Pompki (diamentowe) 3×12 — lekko';
    expect(
      formatGymExerciseLine(
        line,
        'Pompki (diamentowe)',
        [row(0, 12), row(0, 12), row(0, 12)],
        'kg',
        false,
      ),
    ).toBe('- [ ] Pompki (diamentowe) 3×12 — lekko');
    expect(formatGymExerciseLine(line, 'Pompki (diamentowe)', [], 'kg', false)).toBe(
      '- [ ] Pompki (diamentowe) — lekko',
    );
  });

  it('falls back when the line does not start with the name', () => {
    // Rust collapses runs of whitespace in the name.
    expect(
      formatGymExerciseLine(
        '- [ ] Wiosłowanie  (hantel) 30 kg × 10 // lewa',
        'Wiosłowanie (hantel)',
        [row(32, 10)],
        'kg',
        false,
      ),
    ).toBe('- [ ] Wiosłowanie (hantel) 32 kg × 10 // lewa');
    // A line that is not an exercise line at all does not throw.
    expect(() => formatGymExerciseLine('', 'Przysiad', [row(50, 5)], 'kg', false)).not.toThrow();
    expect(formatGymExerciseLine('', 'Przysiad', [row(50, 5)], 'kg', false)).toBe(
      '- [ ] Przysiad 50 kg × 5',
    );
    expect(
      formatGymExerciseLine(
        '- [ ] [[Niedomknięte 40 kg × 5',
        'Niedomknięte',
        [row(45, 5)],
        'kg',
        false,
      ),
    ).toBe('- [ ] Niedomknięte 45 kg × 5');
  });
});
