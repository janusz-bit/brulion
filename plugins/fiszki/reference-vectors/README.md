# fiszki reference vectors

The constants in the `#[cfg(test)] mod tests` of `../src/fsrs.rs` come from these scripts, which run
the reference implementations themselves, never the Rust code:

* `fsrs_reviews.py` — `REVIEWS`: py-fsrs 6.3.3 `Scheduler.review_card`; for the fuzzed rows its
  `random()` is replaced by ts-fsrs 6.0.1 `fnv1aMulberry32Rng(seed + reps)()` from `ts_fsrs_rng.js`.
* `fsrs_formulas.py` — the retrievability, next-interval, fuzz-range, `round` and short-term
  stability tables, from the same py-fsrs functions.
* `osr_schedule.js` — `NOTES`: obsidian-spaced-repetition's `osrSchedule` and
  `DueDateHistogram.findLeastUsedIntervalOverRange`, ported line by line.

To regenerate (py-fsrs needs `typing_extensions`):

```sh
curl -LO https://files.pythonhosted.org/packages/54/a9/a3a2a3c423ee08ced77906a2456631a50d10054c27f83fdf415c02198f93/fsrs-6.3.3-py3-none-any.whl
python3 -m zipfile -e fsrs-6.3.3-py3-none-any.whl pyfsrs
nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [p.typing-extensions])' \
  -c python3 -I fsrs_reviews.py pyfsrs ts_fsrs_rng.js
nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [p.typing-extensions])' \
  -c python3 -I fsrs_formulas.py pyfsrs
node osr_schedule.js
```
