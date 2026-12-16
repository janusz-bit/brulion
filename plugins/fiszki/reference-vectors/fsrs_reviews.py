# SPDX-License-Identifier: MIT
# Prints the `REVIEWS` rows of plugins/fiszki/src/fsrs.rs tests: runs the real py-fsrs 6.3.3 wheel
# (unpacked at argv[1]) and ts-fsrs 6.0.1 fnv1a32/mulberry32 (ts_fsrs_rng.js, argv[2], via node).
import sys, json, math, subprocess
sys.path.insert(0, sys.argv[1])
from datetime import datetime, timedelta, timezone
import fsrs.scheduler as sched
from fsrs import Scheduler, Card, Rating, State

import os
TSRNG = os.path.abspath(sys.argv[2])
def ts_draw(seed):
    out = subprocess.check_output(["node", "-e",
        "const t=require(process.argv[1]);const s=process.argv[2];process.stdout.write(JSON.stringify([t.fnv1a32(s),t.fnv1aMulberry32Rng(s)()]))",
        TSRNG, seed])
    return json.loads(out)

T0 = datetime(2026, 1, 1, tzinfo=timezone.utc)
M = lambda m: timedelta(minutes=m)

def run(name, state, step, s, d, last_off, now_off, g, learning=(1,10), relearning=(10,),
        retention=0.9, max_ivl=36500, seed=None, reps=0, lapses=0):
    # state: 0 new, 1 learning, 2 review, 3 relearning (Rust numbering)
    sc = Scheduler(desired_retention=retention, learning_steps=[M(x) for x in learning],
                   relearning_steps=[M(x) for x in relearning], maximum_interval=max_ivl,
                   enable_fuzzing=seed is not None)
    now = T0 + M(now_off)
    if state == 0:
        card = Card(card_id=1, state=State.Learning, step=0)
    else:
        card = Card(card_id=1, state=State(state), step=step if state != 2 else None,
                    stability=s, difficulty=d, last_review=None if last_off is None else T0 + M(last_off))
    if seed is not None:
        h, draw = ts_draw(f"{seed}{reps + 1}")
        sched.random = lambda: draw
    c, _ = sc.review_card(card, Rating(g), now)
    mins = (c.due - now).total_seconds() / 60
    st = int(c.state)
    if st == 2:
        ivl = round(mins / 1440); assert ivl * 1440 == mins
        due = ivl * 1440
    else:
        ivl = 0
        due = math.floor(mins + 0.5)
    new_lapses = lapses + (1 if state == 2 and g == 1 else 0)
    print(f'    V {{ name: "{name}", state: {state}, step: {step}, s: {s!r}, d: {d!r}, '
          f'last: {last_off if last_off is not None else "NONE"}, now: {now_off}, g: {g}, '
          f'learning: &{list(map(float,learning))}, relearning: &{list(map(float,relearning))}, '
          f'retention: {retention!r}, max_ivl: {max_ivl}, seed: {json.dumps(seed) if seed else "\"\""}, fuzz: {"true" if seed else "false"}, reps: {reps}, lapses: {lapses}, '
          f'out_state: {st}, out_step: {c.step if c.step is not None else 0}, out_s: {c.stability!r}, out_d: {c.difficulty!r}, '
          f'out_ivl: {ivl}, out_due: {due}, out_lapses: {new_lapses} }},')

for g in (1,2,3,4):
    run(f"new_g{g}", 0, 0, 0.0, 0.0, None, 0, g)
for g in (1,2,3,4):
    run(f"learning_step1_same_day_g{g}", 1, 1, 2.3065, 2.118103970459016, -10, 0, g)
for g in (1,2,3,4):
    run(f"learning_step0_after_3_days_g{g}", 1, 0, 1.2931, 5.11, -4320, 0, g)
for g in (1,2,3,4):
    run(f"review_after_12_days_g{g}", 2, 0, 10.0, 5.0, -17280, 0, g, reps=4, lapses=1)
for g in (1,2,3,4):
    run(f"review_same_day_g{g}", 2, 0, 10.0, 5.0, -180, 0, g)
for g in (1,2,3,4):
    run(f"review_overdue_400_days_g{g}", 2, 0, 3.7, 8.9, -576000, 0, g)
for g in (1,2,3,4):
    run(f"relearning_same_day_g{g}", 3, 0, 2.5, 7.0, -10, 0, g)
for g in (1,2,3,4):
    run(f"relearning_after_3_days_g{g}", 3, 0, 0.9, 9.5, -4320, 0, g)
for g in (1,2,3,4):
    run(f"learning_step_beyond_shrunk_steps_g{g}", 1, 3, 3.1, 4.2, -30, 0, g)
for g in (1,2,3,4):
    run(f"relearning_step_beyond_shrunk_steps_g{g}", 3, 2, 1.7, 6.6, -2000, 0, g)
for g in (1,2,3,4):
    run(f"review_no_relearning_steps_g{g}", 2, 0, 15.0, 6.0, -20000, 0, g, relearning=())
for g in (1,3):
    run(f"relearning_no_relearning_steps_g{g}", 3, 0, 2.0, 7.0, -10, 0, g, relearning=())
for g in (1,2,3,4):
    run(f"new_no_learning_steps_g{g}", 0, 0, 0.0, 0.0, None, 0, g, learning=())
for g in (1,2,3):
    run(f"new_single_learning_step_g{g}", 0, 0, 0.0, 0.0, None, 0, g, learning=(1,))
for g in (2,3):
    run(f"learning_three_steps_step1_g{g}", 1, 1, 2.0, 5.0, -10, 0, g, learning=(1,10,60))
for g in (1,2,3,4):
    run(f"review_clock_moved_back_2_days_g{g}", 2, 0, 10.0, 5.0, 2880, 0, g)
for g in (1,3):
    run(f"learning_clock_moved_back_g{g}", 1, 1, 2.3065, 6.0, 90, 0, g)
for g in (1,2,3,4):
    run(f"review_after_100_years_g{g}", 2, 0, 10.0, 5.0, -52560000, 0, g)
for g in (2,3,4):
    run(f"review_retention_80_cap_30_g{g}", 2, 0, 20.0, 4.0, -30000, 0, g, retention=0.8, max_ivl=30)
for g in (2,3,4):
    run(f"review_tiny_stability_g{g}", 2, 0, 0.001, 10.0, -1440, 0, g)
for g, seed, reps in ((2,"a1b2c3d4",5),(3,"a1b2c3d4",5),(4,"a1b2c3d4",5),(3,"0f00ba11",0),(3,"ffffffff",41)):
    run(f"review_fuzzed_{seed}_r{reps}_g{g}", 2, 0, 10.0, 5.0, -17280, 0, g, seed=seed, reps=reps)
for g, seed in ((3,"9e3779b9"),(4,"9e3779b9")):
    run(f"review_fuzzed_long_{seed}_g{g}", 2, 0, 400.0, 3.0, -500000, 0, g, seed=seed, reps=11)
run("review_fuzzed_cap_2", 2, 0, 50.0, 3.0, -100000, 0, 3, max_ivl=2, seed="c0ffee00", reps=2)
