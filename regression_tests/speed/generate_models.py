#!/usr/bin/env python3
"""
Generates the synthetic models and climate/flow data for the speed test suite.

The models each emphasise a different part of the engine's hot path:

  1_sacramento_long   - one Sacramento node over 300 years of daily data.
                        Emphasises raw rainfall-runoff arithmetic.
  2_unregulated_users - parallel river reaches with ~70 unregulated users on
                        plain scalar demands. The CONTROL for model 3: same
                        network, no expressions.
  3_unregulated_users_with_functions - the same reaches and users, but pump
                        capacities and flow thresholds use DynamicInput
                        expressions patterned on real models (laddered max/min
                        shares, node-reference conditionals). The 2-vs-3 gap
                        isolates the cost of expression evaluation.
  4_regulated_system  - three valleys of storages in sequence and parallel,
                        lag+PWL routing, and seasonal regulated users, joining
                        into a common trunk. Emphasises the ordering phase and
                        the storage backward-Euler solver.
  6_unregulated_users_with_tables - the network of models 2 and 3 with every
                        pump capacity a lookup table call: a 1D rating, an
                        exact-match monthly rule, a bilinear surface, and the
                        three combined. Emphasises the table lookups.
  12_unregulated_users_with_stateful_functions - the network of models 2
                        and 3 with every pump rule built on a stateful
                        function: `latch`, the `*_since` family and the
                        `moving_*` windows. Emphasises the once-per-step
                        advance of their state.
  13_ordering_confluences_order_blocks - model 5 with an order-phase var
                        block before every tenth node. Emphasises the order
                        phase's second entry point, which walks nodes and
                        blocks in one list. Model 5 is its CONTROL.
  8_routing           - twelve short chains of routing nodes and nothing else:
                        NLM and PWL, each at x = 1 and x < 1, on ephemeral
                        inflows. The CONTROL for model 9.
  9_routing_reach_losses - the same chains with `evap` and `dimensions` on
                        every node. The 8-vs-9 gap isolates the cost of reach
                        losses.

Deterministic: fixed seeds, so regenerating produces identical files.
The generated .ini and .csv files are committed; do not hand-edit them —
change this script and regenerate instead.
"""

import math
import random
from datetime import date, timedelta
from pathlib import Path

HERE = Path(__file__).parent

# A confluence that gives neither `regulated` nor `harmony_fraction` sends no orders
# upstream: the modeller has not said where they go. It used to behave as the legacy
# link-order mode with a fraction of 0 - nothing to the first regulated link defined,
# everything to the second - and models 4 and 5 were built on that. Their confluences
# now say so, which keeps their results, and the ordering work they were built to
# exercise, exactly what they were. (The confluences in models 2 and 3 stay bare: those
# rivers are unregulated, so there are no orders to direct.)
LEGACY_ALL_TO_SECOND_BRANCH = "harmony_fraction = 0"


# ---------------------------------------------------------------------------
# Data synthesis
# ---------------------------------------------------------------------------

def daily_dates(start_year, n_years):
    """All daily dates from start_year-01-01 through (start_year+n_years-1)-12-31."""
    start = date(start_year, 1, 1)
    end = date(start_year + n_years - 1, 12, 31)
    days = (end - start).days + 1
    return [start + timedelta(days=i) for i in range(days)]


def synth_climate(dates, rng):
    """Seasonal daily rainfall (mm) and PET (mm). Southern-hemisphere phasing."""
    rain, pet = [], []
    for d in dates:
        doy = d.timetuple().tm_yday
        season = math.sin(2.0 * math.pi * (doy - 15) / 365.25)  # +1 mid-summer
        p_wet = 0.16 + 0.10 * season
        depth = rng.expovariate(1.0 / (6.0 + 4.0 * season)) if rng.random() < p_wet else 0.0
        rain.append(depth)
        pet.append(max(0.5, 5.5 + 3.5 * season + rng.gauss(0.0, 0.4)))
    return rain, pet


def synth_flow(dates, rng, scale):
    """Flow-like series (ML/d): baseflow recession plus rain-driven pulses."""
    q = scale
    out = []
    for d in dates:
        doy = d.timetuple().tm_yday
        season = math.sin(2.0 * math.pi * (doy - 15) / 365.25)
        if rng.random() < 0.10 + 0.06 * season:
            q += rng.expovariate(1.0 / (scale * 4.0))  # storm pulse
        q *= 0.94  # recession
        q += scale * 0.03  # persistent baseflow
        out.append(q)
    return out


def synth_ephemeral_flow(dates, rng, scale):
    """Ephemeral flow (ML/d): storm pulses on a fast recession, dry between events."""
    q = 0.0
    out = []
    for d in dates:
        doy = d.timetuple().tm_yday
        season = math.sin(2.0 * math.pi * (doy - 15) / 365.25)
        if rng.random() < EPHEMERAL_STORM_PROB + 0.02 * season:
            q += rng.expovariate(1.0 / (scale * 10.0))  # storm pulse
        q *= EPHEMERAL_RECESSION
        out.append(q if q > scale * 0.02 else 0.0)  # cease to flow
    return out


def write_csv(path, dates, columns):
    """columns: list of (name, values). Dates formatted YYYY-MM-DD."""
    with open(path, "w", newline="\n") as f:
        f.write("Date," + ",".join(name for name, _ in columns) + "\n")
        for i, d in enumerate(dates):
            row = ",".join(f"{vals[i]:.2f}" for _, vals in columns)
            f.write(f"{d.isoformat()},{row}\n")


# ---------------------------------------------------------------------------
# INI assembly
# ---------------------------------------------------------------------------

class ModelBuilder:
    """Accumulates node sections in definition order (which must be topological:
    Kalix requires every link's upstream node to be defined before its
    downstream node)."""

    def __init__(self, title, order_block_every=0):
        self.lines = [f"# {title}", "# Generated by generate_models.py - do not hand-edit.", "",
                      "[kalix]", "# Full period", ""]
        self.outputs = []
        # With order_block_every = n, an order-phase var block that nothing
        # reads goes before every nth node section.
        self.order_block_every = order_block_every
        self.n_nodes = 0
        self.n_order_blocks = 0

    def inputs(self, *files):
        self.lines += ["[data]"] + list(files) + [""]

    def node(self, name, node_type, x, y, props):
        if self.order_block_every and self.n_nodes % self.order_block_every == 0:
            self.lines += [f"[var.probe{self.n_order_blocks}]", "phase = order", "x = 1", ""]
            self.n_order_blocks += 1
        self.n_nodes += 1
        self.lines += [f"[node.{name}]", f"loc = {x:.1f}, {y:.1f}", f"type = {node_type}"]
        self.lines += props + [""]

    def section(self, text):
        self.lines += text.strip("\n").split("\n") + [""]

    def output(self, ref):
        self.outputs.append(ref)

    def write(self, path):
        with open(path, "w", newline="\n") as f:
            f.write("\n".join(self.lines))
            f.write("[outputs]\n" + "\n".join(self.outputs) + "\n")


STORAGE_DIMENSIONS = """dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             0.0      , 0.0        , 0.0       , 0.0,
             0.5      , {v8:.0f}   , {a4:.3f}  , 0.0,
             1.0      , {vf:.0f}   , {af:.3f}  , 0.0,
             1.0003   , {vf1:.0f}  , {af1:.3f} , 1.0E9,
             100.0    , 1.0E9      , {ax:.1f}  , 1.0E9,"""


def storage_props(full_volume, initial_fraction=0.8, order_through=False):
    area_full = full_volume / 300.0
    dims = STORAGE_DIMENSIONS.format(
        v8=full_volume / 8.0, a4=area_full / 4.0,
        vf=full_volume, af=area_full,
        vf1=full_volume + 1.0, af1=area_full * 1.001,
        ax=area_full * 10.0,
    )
    props = [f"initial_volume = {initial_fraction * full_volume:.0f}"]
    if order_through:
        props.append("order_through = true")
    return props + dims.split("\n")


# ---------------------------------------------------------------------------
# Model 1: long-running single Sacramento node
# ---------------------------------------------------------------------------

# A realistic mid-range parameter set (adapted from the picnic calibration).
SAC_PARAMS = ("0.0004, 295.1, 64.2, 0.0119, 0.183, 80.1, 0.0000208, 0.423, "
              "2.043, 0.0000173, 0.000727, 0.000425, 55.3, 0.488, 12.66, 411.8, 0.947")


def build_model_1():
    folder = HERE / "1_sacramento_long"
    folder.mkdir(exist_ok=True)

    rng = random.Random(101)
    dates = daily_dates(1889, 300)
    rain, pet = synth_climate(dates, rng)
    write_csv(folder / "rain.csv", dates, [("rain_mm", rain)])
    write_csv(folder / "mpot.csv", dates, [("pet_mm", pet)])

    m = ModelBuilder("Speed test 1: single Sacramento node, 300 years daily")
    m.inputs("rain.csv", "mpot.csv")
    m.node("catchment", "sacramento", 0, 0, [
        "area = 228",
        "rain = data.rain_csv.by_index.1",
        "evap = data.mpot_csv.by_index.1",
        f"params = {SAC_PARAMS}",
    ])
    m.output("node.catchment.ds_1")
    m.output("node.catchment.flosf")
    m.output("node.catchment.flobf")
    m.output("node.catchment.floin")
    m.write(folder / "kalix.ini")

    (folder / "bench.json").write_text('{"repeats": 15}\n')


# ---------------------------------------------------------------------------
# Model 2: unregulated users with pump capacity functions
# ---------------------------------------------------------------------------

N_REACHES = 6
USERS_PER_REACH = 12


def pump_props(rng, style, head_gauge):
    """Pump/threshold expressions patterned on real unregulated systems."""
    if style == 0:
        return [f"pump = {rng.uniform(2, 30):.1f}"]
    if style == 1:
        cap = rng.uniform(5, 60)
        thresh = rng.uniform(20, 120)
        return [f"pump = max(0, min({cap:.1f}, this.usflow - {thresh:.0f}))"]
    if style == 2:
        caps = sorted(rng.uniform(2, 80) for _ in range(3))
        threshes = sorted(rng.uniform(20, 1500) for _ in range(3))
        terms = ", ".join(f"min({c:.1f}, this.usflow - {t:.0f})"
                          for c, t in zip(caps, threshes))
        return [f"pump = max(0, {terms})"]
    if style == 3:
        thresh = rng.uniform(50, 200)
        cap = rng.uniform(10, 50)
        return [f"pump = if(node.{head_gauge}.dsflow < {thresh:.0f}, 0, {cap:.1f})"]
    # style 4: constant pump gated by a flow threshold expression
    thresh = rng.uniform(30, 100)
    return [
        f"pump = {rng.uniform(3, 20):.1f}",
        f"flow_threshold = max(0.05 * this.usflow, {thresh:.0f})",
    ]


CONTROL_DEMAND = 18.6  # scalar demand for the no-functions control model


def build_unregulated(folder_name, title, pumps=None, tables=None):
    folder = HERE / folder_name
    folder.mkdir(exist_ok=True)

    rng = random.Random(202)
    dates = daily_dates(1925, 100)
    cols = [(f"inflow_{i + 1}", synth_flow(dates, rng, scale=rng.uniform(20, 80)))
            for i in range(N_REACHES)]
    write_csv(folder / "inflows.csv", dates, cols)

    m = ModelBuilder(title)
    m.inputs("inflows.csv")

    reach_ends = []
    for r in range(N_REACHES):
        x = r * 40.0
        inflow = f"r{r}_inflow"
        gauge = f"r{r}_headgauge"
        m.node(inflow, "inflow", x, 0, [
            f"inflow = data.inflows_csv.by_index.{r + 1}",
            f"ds_1 = {gauge}",
        ])
        prev = gauge
        # First user is defined after the gauge; gauge links to it below.
        first_user = f"r{r}_user0"
        m.node(gauge, "gauge", x, 10, [f"ds_1 = {first_user}"])
        for u in range(USERS_PER_REACH):
            name = f"r{r}_user{u}"
            nxt = f"r{r}_user{u + 1}" if u + 1 < USERS_PER_REACH else f"conf{r // 2}"
            if pumps:
                props = ["demand = 999999999"]
                props += pumps(rng, r * USERS_PER_REACH + u, gauge)
            else:
                props = [f"demand = {CONTROL_DEMAND}"]
            props += [f"ds_1 = {nxt}"]
            m.node(name, "unregulated_user", x, 20 + u * 10, props)
            prev = name
        reach_ends.append(prev)

    # Pairs of reaches join at confluences, each draining to a gauge+blackhole.
    for c in range(N_REACHES // 2):
        conf = f"conf{c}"
        gauge = f"outlet_gauge{c}"
        m.node(conf, "confluence", c * 80 + 20, 160, [f"ds_1 = {gauge}"])
        m.node(gauge, "gauge", c * 80 + 20, 170, [f"ds_1 = sink{c}"])
        m.node(f"sink{c}", "blackhole", c * 80 + 20, 180, [])
        m.output(f"node.{gauge}.ds_1")

    if tables:
        m.section(tables)

    for r in (0, 3):
        m.output(f"node.r{r}_user5.diversion")
        m.output(f"node.r{r}_user5.ds_1")
    m.write(folder / "kalix.ini")

    (folder / "bench.json").write_text('{"repeats": 7}\n')


def build_model_2():
    build_unregulated(
        "2_unregulated_users",
        "Speed test 2: unregulated users with scalar demands (control for test 3)",
    )


def build_model_3():
    build_unregulated(
        "3_unregulated_users_with_functions",
        "Speed test 3: unregulated users with pump capacity functions",
        pumps=lambda rng, i, gauge: pump_props(rng, i % 5, gauge),
    )


# ---------------------------------------------------------------------------
# Model 6: unregulated users with lookup tables
# ---------------------------------------------------------------------------

# Sizes typical of real models: a rating of nine breakpoints, a monthly rule
# of twelve columns, and a small surface keyed by two flows.
LOOKUP_TABLES = """
[table.rate]
values = flow, cap,
         0,    0,
         20,   2,
         50,   8,
         100,  15,
         250,  22,
         600,  30,
         1500, 41,
         5000, 55,

[table.rule]
n_cols = 13
values = flow\\month, 1,  2,  3,  4,  5,  6,  7,  8,  9,  10, 11, 12,
         0,          0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,  0,
         30,         5,  5,  4,  3,  2,  1,  1,  2,  3,  4,  5,  5,
         100,        20, 20, 18, 15, 12, 10, 10, 12, 15, 18, 20, 20,
         400,        35, 35, 30, 28, 25, 20, 20, 25, 28, 30, 35, 35,
         1500,       50, 50, 45, 40, 35, 30, 30, 35, 40, 45, 50, 50,
         100000,     60, 60, 55, 50, 45, 40, 40, 45, 50, 55, 60, 60,

[table.share]
n_cols = 7
bilinear = true
values = flow\\head, 0,  25, 75, 150, 400, 2000,
         0,         0,  0,  0,  0,   0,   0,
         20,        0,  1,  2,  3,   4,   4,
         60,        0,  3,  6,  9,   12,  14,
         200,       0,  6,  12, 20,  28,  32,
         800,       0,  8,  18, 30,  44,  52,
         5000,      0,  10, 22, 38,  58,  70,
"""


def table_pump_props(i, head_gauge):
    """Pump expressions that are table lookups: a 1D rating, an exact-match
    monthly rule, a bilinear surface, and the three combined."""
    rate = "table.rate(this.usflow)"
    rule = "table.rule(sim.month, this.usflow)"
    share = f"table.share(node.{head_gauge}.dsflow, this.usflow)"
    return [[f"pump = {rate}"],
            [f"pump = {rule}"],
            [f"pump = {share}"],
            [f"pump = max(0, min({rate}, {rule}) - 0.1 * {share})"]][i % 4]


def build_model_6():
    build_unregulated(
        "6_unregulated_users_with_tables",
        "Speed test 6: unregulated users with pump capacities from lookup tables",
        pumps=lambda rng, i, gauge: table_pump_props(i, gauge),
        tables=LOOKUP_TABLES,
    )


# ---------------------------------------------------------------------------
# Model 12: unregulated users with stateful functions
# ---------------------------------------------------------------------------

WATER_YEAR_START = "sim.new_month && sim.month == 7"


def stateful_pump_props(rng, style, head_gauge):
    """Pump rules that carry state from step to step, patterned on licence
    conditions: a capacity announced once a water year, an annual volume
    limit, a start threshold on a mean flow, a wait after the river drops,
    and a threshold that follows the recent low flow."""
    head = f"node.{head_gauge}.dsflow"
    if style == 0:
        # A bare latch: the capacity is set from the flow on 1 July and held.
        low, high = rng.uniform(3, 12), rng.uniform(15, 40)
        thresh = rng.uniform(20, 120)
        return [f"pump = latch(if({head} > {thresh:.0f}, {high:.1f}, {low:.1f}), "
                f"{WATER_YEAR_START}, {low:.1f})"]
    if style == 1:
        # An annual limit on the volume taken since the water year began.
        cap = rng.uniform(5, 40)
        limit = cap * rng.uniform(60, 200)
        return [f"pump = if(sum_since(this.diversion[-1, 0], {WATER_YEAR_START}) "
                f"< {limit:.0f}, {cap:.1f}, 0)"]
    if style == 2:
        # Pumping starts when the mean flow of the last week passes a threshold.
        cap = rng.uniform(5, 60)
        thresh = rng.uniform(20, 150)
        return [f"pump = if(moving_mean({head}, 7, 0) > {thresh:.0f}, "
                f"max(0, min({cap:.1f}, this.usflow - {thresh:.0f})), 0)"]
    if style == 3:
        # Pumping waits until the river has been above a threshold for five
        # days, and the capacity steps up with the peak of the event so far.
        thresh = rng.uniform(30, 120)
        cap = rng.uniform(10, 50)
        return [f"pump = if(steps_since({head} < {thresh:.0f}) >= 5, "
                f"min({cap:.1f}, 0.1 * max_since(this.usflow, {head} < {thresh:.0f})), 0)"]
    # style 4: a constant pump behind a threshold that follows the lowest flow
    # of the last month, and never falls below a floor.
    floor = rng.uniform(30, 100)
    return [
        f"pump = {rng.uniform(3, 20):.1f}",
        f"flow_threshold = max(1.5 * moving_min(this.usflow, 30, 0), {floor:.0f})",
    ]


def build_model_12():
    build_unregulated(
        "12_unregulated_users_with_stateful_functions",
        "Speed test 12: unregulated users with stateful pump rules",
        pumps=lambda rng, i, gauge: stateful_pump_props(rng, i % 5, gauge),
    )


# ---------------------------------------------------------------------------
# Model 4: heavily regulated system
# ---------------------------------------------------------------------------

def seasonal_order(rng):
    hi = rng.uniform(10, 30)
    lo = rng.uniform(1, 8)
    return f"order = if(sim.month >= 10 || sim.month <= 3, {hi:.1f}, {lo:.1f})"


ROUTING_PWL = """pwl = 0, {t0:.1f},
      50, {t1:.1f},
      500, {t2:.1f},
      100000, {t3:.1f},"""


def routing_props(rng, dest):
    tt = sorted((rng.uniform(0.3, 2.5) for _ in range(4)), reverse=True)
    pwl = ROUTING_PWL.format(t0=tt[0], t1=tt[1], t2=tt[2], t3=tt[3])
    return [f"lag = {rng.choice([0, 1, 1, 2])}"] + pwl.split("\n") + [f"ds_1 = {dest}"]


ACCOUNT_GROUP = """[acc.{user}]
accounts = name,         size, initial,
           {user}_co,     800,  400,
           {user}_annual, 3000, 3000,"""

# Four users at 3,800 each is 15,200, so the cap is sized well above it and never binds:
# tests 10 and 11 then compute the same flows, and their gap is the tree's own cost.
VALLEY_CAP = """[acc.{valley}_caps]
accounts = name,          size,  initial,
           {valley}_cap,  20000, 20000,"""

ANNUAL_REFILL = """[ras.refill]
targets = {targets}
trigger = start_water_year(7)
action = set_full"""


def build_regulated_system(folder_name, title, accounts):
    """Model 4's network. `accounts` is None (no accounts), "list" (every user on a plain
    two-account list) or "combination" (the same list under a `&` with a cap shared by the
    user's valley). The three share one random sequence, so the networks are identical."""
    folder = HERE / folder_name
    folder.mkdir(exist_ok=True)

    rng = random.Random(303)
    dates = daily_dates(1925, 100)
    cols = [(f"inflow_{i + 1}", synth_flow(dates, rng, scale=rng.uniform(30, 90)))
            for i in range(6)]
    write_csv(folder / "inflows.csv", dates, cols)

    m = ModelBuilder(title)
    m.inputs("inflows.csv")

    users = []  # (user, valley), in definition order

    def user_props(user, valley):
        users.append((user, valley))
        props = [seasonal_order(rng)]
        if accounts == "list":
            props.append(f"accounts = {user}_co, {user}_annual")
        elif accounts == "combination":
            props.append(f"accounts = ({user}_co | {user}_annual) & {valley}_cap")
        return props

    valley_ends = []
    for v in range(3):
        x = v * 60.0
        # Main stem: inflow -> headwater storage -> routing -> 2 users
        m.node(f"v{v}_inflow_a", "inflow", x, 0, [
            f"inflow = data.inflows_csv.by_index.{v * 2 + 1}",
            f"ds_1 = v{v}_headwater_dam",
        ])
        m.node(f"v{v}_headwater_dam", "storage", x, 10,
               storage_props(80_000) + [f"ds_1 = v{v}_route_a"])
        m.node(f"v{v}_route_a", "routing", x, 20, routing_props(rng, f"v{v}_user_a0"))
        m.node(f"v{v}_user_a0", "regulated_user", x, 30,
               user_props(f"v{v}_user_a0", f"v{v}") + [f"ds_1 = v{v}_user_a1"])
        m.node(f"v{v}_user_a1", "regulated_user", x, 40,
               user_props(f"v{v}_user_a1", f"v{v}") + [f"ds_1 = v{v}_junction"])

        # Parallel branch: inflow -> storage -> routing, joins main stem
        m.node(f"v{v}_inflow_b", "inflow", x + 20, 0, [
            f"inflow = data.inflows_csv.by_index.{v * 2 + 2}",
            f"ds_1 = v{v}_branch_dam",
        ])
        m.node(f"v{v}_branch_dam", "storage", x + 20, 10,
               storage_props(30_000) + [f"ds_1 = v{v}_route_b"])
        m.node(f"v{v}_route_b", "routing", x + 20, 20, routing_props(rng, f"v{v}_junction"))

        # Junction, then an order-through re-regulating storage and more demand.
        # The confluences in this model split orders in the legacy link-order mode
        # (LEGACY_ALL_TO_SECOND_BRANCH, above).
        m.node(f"v{v}_junction", "confluence", x + 10, 50,
               [LEGACY_ALL_TO_SECOND_BRANCH, f"ds_1 = v{v}_midstorage"])
        m.node(f"v{v}_midstorage", "storage", x + 10, 60,
               storage_props(15_000, order_through=True) + [f"ds_1 = v{v}_route_c"])
        m.node(f"v{v}_route_c", "routing", x + 10, 70, routing_props(rng, f"v{v}_user_c0"))
        m.node(f"v{v}_user_c0", "regulated_user", x + 10, 80,
               user_props(f"v{v}_user_c0", f"v{v}") + [f"ds_1 = v{v}_user_c1"])
        m.node(f"v{v}_user_c1", "regulated_user", x + 10, 90,
               user_props(f"v{v}_user_c1", f"v{v}") + [f"ds_1 = v{v}_gauge"])
        end = f"v{v}_gauge"
        valley_ends.append(end)

    # Valleys 0+1 join, then join valley 2, into a trunk storage and users.
    m.node("v0_gauge", "gauge", 10, 100, ["ds_1 = trunk_conf_a"])
    m.node("v1_gauge", "gauge", 70, 100, ["ds_1 = trunk_conf_a"])
    m.node("trunk_conf_a", "confluence", 40, 110, [LEGACY_ALL_TO_SECOND_BRANCH, "ds_1 = trunk_route_a"])
    m.node("trunk_route_a", "routing", 40, 120, routing_props(rng, "trunk_user_a"))
    m.node("trunk_user_a", "regulated_user", 40, 130,
           user_props("trunk_user_a", "trunk") + ["ds_1 = trunk_conf_b"])
    m.node("v2_gauge", "gauge", 130, 100, ["ds_1 = trunk_conf_b"])
    m.node("trunk_conf_b", "confluence", 80, 140, [LEGACY_ALL_TO_SECOND_BRANCH, "ds_1 = trunk_dam"])
    m.node("trunk_dam", "storage", 80, 150,
           storage_props(120_000) + ["ds_1 = trunk_route_b"])
    m.node("trunk_route_b", "routing", 80, 160, routing_props(rng, "trunk_user_b0"))
    m.node("trunk_user_b0", "regulated_user", 80, 170,
           user_props("trunk_user_b0", "trunk") + ["ds_1 = trunk_user_b1"])
    m.node("trunk_user_b1", "regulated_user", 80, 180,
           user_props("trunk_user_b1", "trunk") + ["ds_1 = trunk_user_b2"])
    m.node("trunk_user_b2", "regulated_user", 80, 190,
           user_props("trunk_user_b2", "trunk") + ["ds_1 = outlet_gauge"])
    m.node("outlet_gauge", "gauge", 80, 200, ["ds_1 = sink"])
    m.node("sink", "blackhole", 80, 210, [])

    m.output("node.outlet_gauge.ds_1")
    for v in range(3):
        m.output(f"node.v{v}_headwater_dam.volume")
        m.output(f"node.v{v}_midstorage.volume")
        m.output(f"node.v{v}_user_c0.diversion")
    m.output("node.trunk_dam.volume")

    # The accounts: one group per user, a cap per valley for the combination, and one rule
    # refilling them all each water year, so the balances bind in the summer of a dry year
    # and the walks through them do real work.
    if accounts is not None:
        groups = [f"acc.{user}" for user, _ in users]
        valleys = []
        for _, valley in users:
            if valley not in valleys:
                valleys.append(valley)
        for user, _ in users:
            m.section(ACCOUNT_GROUP.format(user=user))
        if accounts == "combination":
            for valley in valleys:
                m.section(VALLEY_CAP.format(valley=valley))
            groups += [f"acc.{valley}_caps" for valley in valleys]
        m.section(ANNUAL_REFILL.format(targets=", ".join(groups)))
        m.output("node.v0_user_a0.order")
        m.output("acc.v0_user_a0_annual.closing_balance")
        if accounts == "combination":
            m.output("acc.v0_cap.closing_balance")
    m.write(folder / "kalix.ini")

    (folder / "bench.json").write_text('{"repeats": 7}\n')


def build_model_4():
    build_regulated_system("4_regulated_system",
                           "Speed test 4: storages in sequence and parallel, routing, regulated users",
                           accounts=None)


def build_model_10():
    build_regulated_system("10_regulated_system_accounts",
                           "Speed test 10: the regulated system of test 4, every user on two accounts (control for test 11)",
                           accounts="list")


def build_model_11():
    build_regulated_system("11_regulated_system_account_combinations",
                           "Speed test 11: the regulated system of test 4, every user on (co | annual) & valley cap",
                           accounts="combination")


# ---------------------------------------------------------------------------
# Model 5: ordering-heavy network (confluence density and node-array size)
# ---------------------------------------------------------------------------

# Shaped on the topology of a real regulated valley model: ~110 nodes, ten
# confluences, and a long ordering chain through storages, order controls, a
# splitter diamond and a loss. Model 4 is the closest sibling but has five
# confluences (all in legacy link-order mode) and about half the nodes, so it can
# see neither the per-confluence ordering cost nor the cache pressure that a
# large NodeEnum array puts on per-node struct size -- the effect behind the
# 2026-08 ConfluenceNode field-order regression (ADR-0004
# §3.4 and its Amendments). All three confluence ordering modes appear here: legacy link-order, a
# single `regulated` name (all orders up one pathway), and two `regulated`
# names split by harmony_fraction, which no other speed model exercises.
#
# Synthetic throughout: the topology is modelled on a real system, none of
# its names, parameters or data are used.

def build_ordering_confluences(folder_name, title, order_block_every=0):
    folder = HERE / folder_name
    folder.mkdir(exist_ok=True)

    rng = random.Random(505)
    dates = daily_dates(1890, 130)
    cols = [(f"inflow_{i + 1}", synth_flow(dates, rng, scale=rng.uniform(20, 80)))
            for i in range(10)]
    write_csv(folder / "inflows.csv", dates, cols)

    m = ModelBuilder(title, order_block_every)
    m.inputs("inflows.csv")

    def reach(prefix, n, x, y0, dest):
        """A chain of n reporting gauges ending at dest. Real valley models
        carry many of these; they are cheap per step but they are what makes
        the node array big."""
        for k in range(n):
            nxt = dest if k == n - 1 else f"{prefix}_g{k + 1}"
            m.node(f"{prefix}_g{k}", "gauge", x, y0 + k * 4, [f"ds_1 = {nxt}"])

    # --- Eight headwater tributaries -------------------------------------
    # The first five are storage-regulated, so orders propagate up through a
    # dam; the rest are unregulated headwaters that only pass flow.
    for t in range(8):
        x = t * 25.0
        m.node(f"t{t}_inflow", "inflow", x, 0, [
            f"inflow = data.inflows_csv.by_index.{t + 1}",
            f"ds_1 = t{t}_head",
        ])
        if t < 5:
            m.node(f"t{t}_head", "storage", x, 10,
                   storage_props(40_000 + t * 5_000) + [f"ds_1 = t{t}_route"])
            m.node(f"t{t}_route", "routing", x, 20, routing_props(rng, f"t{t}_ureg"))
        else:
            m.node(f"t{t}_head", "gauge", x, 10, [f"ds_1 = t{t}_route"])
            m.node(f"t{t}_route", "gauge", x, 20, [f"ds_1 = t{t}_ureg"])
        m.node(f"t{t}_ureg", "unregulated_user", x, 30, [
            f"demand = {rng.uniform(2, 9):.1f}",
            f"ds_1 = t{t}_g0",
        ])
        reach(f"t{t}", 3, x, 40, f"c0{t // 2}")

    # --- Merge cascade: 8 tributaries -> 4 -> 2 -> 1 ----------------------
    # Each level mixes the confluence ordering modes on purpose.
    m.node("c00", "confluence", 12, 60, [LEGACY_ALL_TO_SECOND_BRANCH, "ds_1 = c10"])   # legacy, constant
    m.node("c01", "confluence", 62, 60, [                                  # one name
        "regulated = t2_g2", "ds_1 = c10"])
    m.node("c02", "confluence", 112, 60, [                                 # two names
        "regulated = t4_g2, t5_g2",
        "harmony_fraction = if(sim.month >= 10 || sim.month <= 3, 0.7, 0.35)",
        "ds_1 = c11"])
    m.node("c03", "confluence", 162, 60, [LEGACY_ALL_TO_SECOND_BRANCH, "ds_1 = c11"])  # legacy, constant

    m.node("c10", "confluence", 37, 75, ["regulated = c00", "ds_1 = c20"])
    m.node("c11", "confluence", 137, 75, ["harmony_fraction = 0.4", "ds_1 = c20"])

    m.node("c20", "confluence", 87, 90, [
        "regulated = c10, c11",
        "harmony_fraction = if(sim.month >= 10 || sim.month <= 3, 0.6, 0.45)",
        "ds_1 = trunk_oc0"])

    # --- Trunk: order control, routing, regulated demand ------------------
    m.node("trunk_oc0", "order_control", 87, 100, ["max_order = 900", "ds_1 = trunk_route"])
    m.node("trunk_route", "routing", 87, 110, routing_props(rng, "trunk_u0"))
    for u in range(5):
        nxt = f"trunk_u{u + 1}" if u < 4 else "trunk_split"
        m.node(f"trunk_u{u}", "regulated_user", 87, 120 + u * 6,
               [seasonal_order(rng), f"ds_1 = {nxt}"])

    # --- Splitter diamond, rejoining at a confluence ----------------------
    m.node("trunk_split", "splitter", 87, 155, [
        "table = 0, 0,",
        "        400, 120,",
        "        100000, 120,",
        "ds_1 = a_g0", "ds_2 = b_g0"])
    reach("a", 4, 67, 165, "a_loss")
    m.node("a_loss", "loss", 67, 185, [
        "table = 0, 0,",
        "        60, 12,",
        "        400, 30,",
        "        999999, 30,",
        "ds_1 = c30"])
    reach("b", 4, 107, 165, "c30")
    m.node("c30", "confluence", 87, 195, [LEGACY_ALL_TO_SECOND_BRANCH, "ds_1 = trunk_oc1"])

    # --- Lower trunk, with two side tributaries joining -------------------
    m.node("trunk_oc1", "order_control", 87, 205, ["min_order = 5", "ds_1 = trunk_g0"])
    reach("trunk", 5, 87, 215, "c31")

    m.node("s0_inflow", "inflow", 150, 205, [
        "inflow = data.inflows_csv.by_index.9", "ds_1 = s0_ureg"])
    m.node("s0_ureg", "unregulated_user", 150, 212,
           [f"demand = {rng.uniform(2, 9):.1f}", "ds_1 = s0_g0"])
    reach("s0", 3, 150, 220, "c31")
    m.node("c31", "confluence", 118, 240, ["regulated = trunk_g4", "ds_1 = trunk_u5"])

    for u in range(5, 10):
        nxt = f"trunk_u{u + 1}" if u < 9 else "c32"
        m.node(f"trunk_u{u}", "regulated_user", 118, 250 + (u - 5) * 6,
               [seasonal_order(rng), f"ds_1 = {nxt}"])

    m.node("s1_inflow", "inflow", 180, 250, [
        "inflow = data.inflows_csv.by_index.10", "ds_1 = s1_ureg"])
    m.node("s1_ureg", "unregulated_user", 180, 257,
           [f"demand = {rng.uniform(2, 9):.1f}", "ds_1 = s1_g0"])
    reach("s1", 3, 180, 265, "c32")
    m.node("c32", "confluence", 148, 285, [LEGACY_ALL_TO_SECOND_BRANCH, "ds_1 = outlet_g0"])

    reach("outlet", 2, 148, 295, "sink")
    m.node("sink", "blackhole", 148, 310, [])

    m.output("node.outlet_g1.ds_1")
    m.output("node.c20.ds_1_order")
    m.output("node.c20.harmony_fraction")
    for t in range(5):
        m.output(f"node.t{t}_head.volume")
    m.write(folder / "kalix.ini")

    (folder / "bench.json").write_text('{"repeats": 5}\n')


def build_model_5():
    build_ordering_confluences(
        "5_ordering_confluences",
        "Speed test 5: ordering through a cascade of confluences",
    )


def build_model_13():
    """Model 5 with an order-phase var block before every tenth node. Nothing
    reads the blocks, so the flows are model 5's. The blocks put the model on
    the order phase's second entry point, which walks the visited nodes and
    the blocks in one list (ADR-0008, amendment of 2026-11-12)."""
    build_ordering_confluences(
        "13_ordering_confluences_order_blocks",
        "Speed test 13: ordering through confluences, with order-phase var blocks",
        order_block_every=10,
    )


def build_model_7():
    """Fields: 25 farm storages, each supplying four irrigated fields with one
    crop apiece, 20 years daily. Exists so a change to the field node can be
    timed against a model that is mostly fields (ADR-0004 §4); nothing else in
    the suite contains one. The order rules are the IDE template's, so the
    expression evaluator's share (two offset reads per crop per step) is the
    same as a real farm model carries."""
    folder = HERE / "7_fields"
    folder.mkdir(exist_ok=True)

    rng = random.Random(606)
    dates = daily_dates(1990, 20)
    rain, pet = synth_climate(dates, rng)
    write_csv(folder / "climate.csv", dates, [("rain", rain), ("pet", pet)])
    cols = [(f"inflow_{i + 1}", synth_flow(dates, rng, scale=rng.uniform(40, 120)))
            for i in range(5)]
    write_csv(folder / "inflows.csv", dates, cols)

    m = ModelBuilder("Speed test 7: farm storages supplying 100 fields with crops")
    m.inputs("climate.csv", "inflows.csv")
    m.lines += [
        "[crop.cotton]", "root_depth = 900", "p = 0.65",
        "kc = Day, Kc,", "     0,   0.35,", "     30,  0.35,", "     70,  1.2,", "     130, 1.2,", "     180, 0.6,",
        "season_len = 180", "",
        "[crop.lucerne]", "root_depth = 1200", "p = 0.55", "kc = 0.95", "",
        "[crop.bare_soil]", "root_depth = 600", "kc = 0.4", "",
    ]
    for f in range(25):
        x = (f % 5) * 40.0
        y = (f // 5) * 60.0
        m.node(f"s{f}_inflow", "inflow", x, y, [
            f"inflow = data.inflows_csv.by_index.{f % 5 + 1}",
            f"ds_1 = s{f}_dam",
        ])
        outlets = [f"ds_{k + 1}_outlet = 0, 500" for k in range(4)]
        links = [f"ds_{k + 1} = s{f}_field{k}" for k in range(4)]
        m.node(f"s{f}_dam", "storage", x, y + 10,
               storage_props(3_000 + f * 100, initial_fraction=0.9) + outlets + links)
        for k in range(4):
            cotton = (f + k) % 2 == 0
            area = rng.uniform(1.0, 4.0)
            props = [
                f"area = {area:.2f}",
                f"available_water = {rng.choice([120, 150, 180])}",
                "rain = data.climate_csv.by_name.rain",
                "evap = data.climate_csv.by_name.pet",
                f"efficiency = {rng.choice([0.7, 0.8, 0.9])}",
                "fallow = bare_soil",
            ]
            if cotton:
                props += [
                    "crop_1 = cotton",
                    "crop_1_plant = if(sim.month == 10 && sim.day == 15, this.area, 0)",
                ]
            else:
                props += [
                    "crop_1 = lucerne",
                    "crop_1_plant = if(sim.year == 1990 && sim.month == 3 && sim.day == 1, this.area, 0)",
                ]
            props += [
                "crop_1_order = this.crop_1_area * clamp(this.crop_1_depletion[-1, 0] - 40, 0, 120) / this.efficiency - this.crop_1_orders_en_route[-1, 0]",
                f"ds_1 = s{f}_sink",
            ]
            m.node(f"s{f}_field{k}", "field", x + 5 + k * 8, y + 25, props)
        m.node(f"s{f}_sink", "blackhole", x + 15, y + 40, [])
    m.output("node.s0_dam.volume")
    m.output("node.s0_field0.crop_1_depletion")
    m.output("node.s24_field3.supply")
    m.write(folder / "kalix.ini")
    (folder / "bench.json").write_text('{"repeats": 7}\n')


# ---------------------------------------------------------------------------
# Models 8 and 9: routing only, without and with reach losses
# ---------------------------------------------------------------------------

EPHEMERAL_STORM_PROB = 0.035
EPHEMERAL_RECESSION = 0.85

N_ROUTING_CHAINS = 12
ROUTING_CHAIN_LENGTH = 3
ROUTING_X_GENERAL = 0.3

# Top row well inside the inflow range, so storm peaks route above the table.
ROUTING_ONLY_PWL = """pwl = 0, {t0:.1f},
      20, {t1:.1f},
      100, {t2:.1f},
      500, {t3:.1f},"""

# Three rows at zero flow (the dead pool filling), then area rising with flow.
DIMENSIONS = """dimensions = flow, dead_volume, area,
             0, 0, 0,
             0, {d1:.0f}, {a1:.3f},
             0, {d:.0f}, {a2:.3f},
             20, {d:.0f}, {a3:.3f},
             100, {d:.0f}, {a4:.3f},
             500, {d:.0f}, {a5:.3f},
             5000, {d:.0f}, {a6:.3f},"""


def routing_only_props(rng, chain):
    """A quarter of the chains each: NLM x = 1, NLM x < 1, PWL x = 1, PWL x < 1."""
    method = chain * 4 // N_ROUTING_CHAINS
    x = 1 if method % 2 == 0 else ROUTING_X_GENERAL
    props = ["n_divs = 5", f"x = {x}"]
    if method < 2:
        props.append(f"nlm = {rng.uniform(15000, 45000):.0f}, {rng.uniform(0.6, 0.9):.2f}")
    else:
        tt = sorted((rng.uniform(0.3, 2.5) for _ in range(4)), reverse=True)
        props += ROUTING_ONLY_PWL.format(t0=tt[0], t1=tt[1], t2=tt[2], t3=tt[3]).split("\n")
    return props


def reach_loss_props(rng):
    d = rng.uniform(120, 280)   # dead volume (ML)
    a = rng.uniform(0.3, 0.7)   # area at full pool (km2)
    table = DIMENSIONS.format(d1=d / 2, d=d, a1=0.6 * a, a2=a, a3=1.3 * a, a4=2 * a, a5=4 * a, a6=8 * a)
    return ["evap = data.pet_csv.by_index.1"] + table.split("\n")


def build_routing_only(folder_name, title, with_reach_losses):
    folder = HERE / folder_name
    folder.mkdir(exist_ok=True)

    # Separate generators, so both models get the same inflows and routing parameters.
    rng = random.Random(606)
    loss_rng = random.Random(707)
    dates = daily_dates(1925, 40)
    cols = [(f"inflow_{c + 1}", synth_ephemeral_flow(dates, rng, scale=rng.uniform(30, 90)))
            for c in range(N_ROUTING_CHAINS)]
    write_csv(folder / "inflows.csv", dates, cols)

    m = ModelBuilder(title)
    if with_reach_losses:
        _, pet = synth_climate(dates, loss_rng)
        write_csv(folder / "pet.csv", dates, [("pet_mm", pet)])
        m.inputs("inflows.csv", "pet.csv")
    else:
        m.inputs("inflows.csv")

    for c in range(N_ROUTING_CHAINS):
        x = c * 20.0
        m.node(f"inflow_{c}", "inflow", x, 0, [
            f"inflow = data.inflows_csv.by_index.{c + 1}", f"ds_1 = r{c}_0"])
        for i in range(ROUTING_CHAIN_LENGTH):
            last = i == ROUTING_CHAIN_LENGTH - 1
            props = routing_only_props(rng, c)
            if with_reach_losses:
                props += reach_loss_props(loss_rng)
            m.node(f"r{c}_{i}", "routing", x, 10 * (i + 1), props + [f"ds_1 = {'sink' if last else f'r{c}_{i + 1}'}"])
        m.output(f"node.r{c}_{ROUTING_CHAIN_LENGTH - 1}.ds_1")
    m.node("sink", "blackhole", 70, 10 * (ROUTING_CHAIN_LENGTH + 1), [])

    if with_reach_losses:
        for c in range(0, N_ROUTING_CHAINS, N_ROUTING_CHAINS // 4):  # one node per solver case
            m.output(f"node.r{c}_0.evap_vol")
    m.write(folder / "kalix.ini")

    (folder / "bench.json").write_text('{"repeats": 7}\n')


def build_model_8():
    build_routing_only("8_routing", "Speed test 8: routing only, NLM and PWL (control for test 9)",
                       with_reach_losses=False)


def build_model_9():
    build_routing_only("9_routing_reach_losses", "Speed test 9: routing with reach losses",
                       with_reach_losses=True)


if __name__ == "__main__":
    build_model_1()
    build_model_2()
    build_model_3()
    build_model_4()
    build_model_5()
    build_model_6()
    build_model_7()
    build_model_8()
    build_model_9()
    build_model_10()
    build_model_11()
    build_model_12()
    build_model_13()
    print("Generated speed test models 1-13.")
