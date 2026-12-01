Speed test suite
===========================

A performance-focused sibling of the simulation regression suite: synthetic
models, each emphasising a different part of the engine's hot path, run
repeatedly against the release binary with per-phase timings recorded.

Run it:
> cargo build --release
> ./run_speed_tests.py          (all tests)
> ./run_speed_tests.py 2        (only tests whose folder starts with "2")

Tests are auto-detected: any numbered folder containing kalix.ini. Repeats per
test come from the folder's bench.json ("repeats"). Each test gets one warmup
run before the timed runs.

The models
----------
1_sacramento_long    Single Sacramento node, 300 years daily. Raw
                     rainfall-runoff arithmetic; also the largest CSV load.
2_unregulated_users  Six parallel reaches, 72 unregulated users on plain
                     scalar demands. The CONTROL for test 3: identical
                     network, no expressions.
3_unregulated_users_with_functions
                     The same reaches and users, with pump capacity and
                     flow-threshold expressions patterned on real unregulated
                     systems. The 2-vs-3 gap isolates the cost of DynamicInput
                     expression evaluation (2026-07 baseline: 35 vs 183 ms).
4_regulated_system   Three valleys of storages (series + parallel), lag+PWL
                     routing, seasonal regulated users, joining into a trunk.
                     Ordering phase and the storage backward-Euler solver.
5_ordering_confluences
                     ~110 nodes and ten confluences: a merge cascade of eight
                     tributaries into a trunk with order controls, a splitter
                     diamond and a loss, 130 years daily. Shaped on a real
                     regulated valley (synthetic throughout - no real names,
                     parameters or data). Exists because model 4 has half the
                     nodes and five confluences, all in legacy link-order mode, so it
                     sees neither confluence-mode cost nor the cache pressure a
                     large node array puts on per-node struct size. The only
                     model exercising two-name `regulated` + harmony_fraction.
6_unregulated_users_with_tables
                     The network of tests 2 and 3 with every pump capacity a
                     lookup table call: a 1D rating, an exact-match monthly
                     rule, a bilinear surface, and the three combined, on
                     tables of 6 to 12 keys. The only model that calls a
                     table; the 2-vs-6 gap is the cost of the lookups and the
                     expressions around them.
7_fields             25 farm storages each supplying four irrigated fields,
                     100 fields with one crop apiece (cotton on a kc curve
                     with a season, or lucerne), the IDE template's order
                     rule, 20 years daily. The only model with fields: a
                     change to the field node is timed here. The field's own
                     code is about a third of its cost; the order expression
                     (two offset reads per crop per step) is the rest.
8_routing            Twelve chains of three routing nodes and nothing else,
                     40 years daily on ephemeral inflows (about 30% dry days,
                     storm peaks above the PWL tables). Three chains each of
                     NLM x = 1, NLM x < 1, PWL x = 1 and PWL x < 1, all with
                     five divisions. The only model with NLM routing, and the
                     CONTROL for test 9: identical network, no reach losses.
9_routing_reach_losses
                     The same chains with `evap` and `dimensions` on every
                     node: dead pools that drain in dry spells and refill.
                     Losses change which steps flow: a reach whose wedge has
                     drained into its pool has no outflow and skips the
                     routing solve, so test 9 has about twice the no-outflow
                     steps of test 8 and runs faster than its control. The
                     8-vs-9 gap is the feature on a different mix of steps,
                     not a per-step price. With the pools removed, so both
                     models flow on the same steps, the losses measured
                     +4.9% on an Apple M5, about 8 ns per node-step.
10_regulated_system_accounts
                     The network of test 4, every regulated user on a plain
                     list of two accounts (a carryover pool and an annual
                     account) refilled each water year. The annual accounts
                     bind in a dry summer. The 4-vs-10 gap is the cost of
                     the plain account list, and 10 is the CONTROL for 11.
11_regulated_system_account_combinations
                     The same, every user on `(co | annual) & valley_cap`.
                     The valley caps are sized never to bind, so 10 and 11
                     compute the same flows and the 10-vs-11 gap is the cost
                     of the combination tree: one more account touched and
                     the tree walk, per user per step.
12_unregulated_users_with_stateful_functions
                     The network of tests 2 and 3 with every pump rule built
                     on a stateful function: a bare `latch` set each water
                     year, an annual limit on `sum_since`, a start threshold
                     on `moving_mean`, a wait on `steps_since` with
                     `max_since`, and a threshold on `moving_min`. The only
                     model that calls a stateful function. Test 2 is its
                     control: the 2-vs-12 gap is the cost of the rules,
                     their once-per-step advance included. It is also the
                     only model that reads a `sim.new_*` flag, so the gap
                     includes the per-step update of the calendar flags.
                     Test 3 is the same network on expressions with no
                     state (57 of them, against 72 here).
13_ordering_confluences_order_blocks
                     Test 5 with an order-phase var block before every tenth
                     node: 11 blocks, each one constant that nothing reads.
                     A model with an order-phase block takes the order
                     phase's second entry point, which walks the visited
                     nodes and the blocks in one list. No other speed model
                     takes it. It computes the flows of test 5, its CONTROL,
                     so the 5-vs-13 gap is the cost of that walk and of
                     evaluating the blocks.

Models and data are generated by generate_models.py (deterministic seeds).
Do not hand-edit the generated .ini/.csv files - change the generator and
regenerate.

Reading the numbers
-------------------
- Compare the MIN of repeated runs: it is the least contaminated by OS noise.
- Numbers are only comparable within one machine (join on hostname).
- speed_results_analysis.ipynb is the team dashboard: everyone sees all
  machines and all histories on one view (colour = machine; tests are
  panels; each machine's drift is indexed to its own latest measurement).
  Re-run all cells after adding results.
- speed_results.csv is the long-term results database: one row per test per
  run, recording commit (sha, date, dirty flag), environment (user, hostname,
  os, cpu, rustc), and per-phase metrics. It lets the team track performance
  drift across months - including drift from compiler upgrades (rustc_version)
  and releases (kalix_version). Rows with commit_dirty=true are development
  noise; filter them for drift analysis. Re-run the suite whenever you touch
  the hot path (per ADR-0004 §4).
