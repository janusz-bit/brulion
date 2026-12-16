# SPDX-License-Identifier: MIT
# Prints the formula tables of plugins/fiszki/src/fsrs.rs tests from the real py-fsrs 6.3.3 wheel
# (unpacked at argv[1]): retrievability, next interval, fuzz range ends, round, short-term stability.
import sys, json, math, subprocess
sys.path.insert(0, sys.argv[1])
from datetime import datetime, timedelta, timezone
import fsrs.scheduler as sched
from fsrs import Scheduler, Card, Rating, State
T0 = datetime(2026, 1, 1, tzinfo=timezone.utc)
sc = Scheduler()
print("// retrievability (elapsed days, s, r)")
for e, s in ((0,1.0),(1,1.0),(3,2.5),(12,10.0),(365,10.0),(36500,0.001),(5,1e6)):
    c = Card(card_id=1, state=State.Review, stability=s, difficulty=5.0, last_review=T0)
    print(f"    ({e}.0, {s!r}, {sc.get_card_retrievability(c, T0 + timedelta(days=e))!r}),")
print("// next_interval (retention, max, s, days)")
for ret, mx, s in ((0.9,36500,0.001),(0.9,36500,0.212),(0.9,36500,1.2931),(0.9,36500,2.5),(0.9,36500,10.0),(0.9,36500,123.456),(0.9,36500,1e9),(0.8,36500,10.0),(0.95,36500,10.0),(0.99,36500,100.0),(0.7,30,20.0),(0.9,1,500.0)):
    s2 = Scheduler(desired_retention=ret, maximum_interval=mx)
    print(f"    ({ret!r}, {mx}, {s!r}, {s2._next_interval(stability=s)}),")
print("// fuzz range (max, days, lo, hi)")
for mx, days in ((36500,3),(36500,4),(36500,5),(36500,7),(36500,8),(36500,13),(36500,20),(36500,21),(36500,100),(36500,365),(36500,36500),(2,3),(1,3),(1,100),(10,8),(5,100)):
    s2 = Scheduler(maximum_interval=mx)
    sched.random = lambda: 0.0
    lo = s2._get_fuzzed_interval(interval=timedelta(days=days)).days
    sched.random = lambda: 1.0 - 2**-32
    hi = s2._get_fuzzed_interval(interval=timedelta(days=days)).days
    print(f"    ({mx}, {days}, {lo}, {hi}),")
print("// round (python round)")
for x in (0.5,1.5,2.5,3.5,4.5,-0.5,-1.5,-2.5,-3.5,0.49999999999999994,2.5000000000000004,-2.4999999999999996,1e15+0.5,7.0,-7.0,0.0):
    print(f"    ({x!r}, {round(x)}),")
print("// short-term stability incl. hard")
for s, g in ((0.5,2),(5.0,2),(5.0,1),(0.001,1),(100.0,3),(0.5,4)):
    print(f"    ({s!r}, {g}, {sc._short_term_stability(stability=s, rating=Rating(g))!r}),")
