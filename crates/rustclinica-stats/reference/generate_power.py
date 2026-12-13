"""Reference values for the rustclinica-stats sample size and power tests.

Development tool only (not used at runtime). Regenerate with:
    python3 crates/rustclinica-stats/reference/generate_power.py > crates/rustclinica-stats/src/reference_power.rs
Requires scipy, statsmodels and lifelines.

Where a library implements the method, its own function is used: statsmodels for t-tests,
Cohen's h and ANOVA, lifelines for Freedman's survival formula. The remaining methods are
written out from their papers (Fleiss; Fisher's z; Schoenfeld 1983; Hanley and McNeil 1982;
Buderer 1996) and solved with scipy.optimize.brentq, independently of the Rust code.
"""
import math

import lifelines
import scipy
import statsmodels
from lifelines.statistics import power_under_cph, sample_size_necessary_under_cph
from scipy import stats
from scipy.optimize import brentq
from statsmodels.stats.power import FTestAnovaPower, NormalIndPower, TTestIndPower, TTestPower
from statsmodels.stats.proportion import proportion_effectsize

norm = stats.norm


def z_power(diff, se0, se1, alpha, two_sided=True):
    diff = abs(diff)
    if two_sided:
        c = norm.isf(alpha / 2)
        return norm.cdf((diff - c * se0) / se1) + norm.cdf((-diff - c * se0) / se1)
    c = norm.isf(alpha)
    return norm.cdf((diff - c * se0) / se1)


def pooled(p1, p2, n1, n2, alpha, two_sided=True):
    pbar = (n1 * p1 + n2 * p2) / (n1 + n2)
    se0 = math.sqrt(pbar * (1 - pbar) * (1 / n1 + 1 / n2))
    se1 = math.sqrt(p1 * (1 - p1) / n1 + p2 * (1 - p2) / n2)
    return z_power(p2 - p1, se0, se1, alpha, two_sided)


def one_prop(p0, p1, n, alpha, two_sided=True):
    return z_power(p1 - p0, math.sqrt(p0 * (1 - p0) / n), math.sqrt(p1 * (1 - p1) / n), alpha, two_sided)


def corr(r, r0, n, alpha, two_sided=True):
    return z_power((math.atanh(r) - math.atanh(r0)) * math.sqrt(n - 3), 1, 1, alpha, two_sided)


def schoenfeld(hr, pe1, pe2, n1, n2, alpha, two_sided=True):
    d = n1 * pe1 + n2 * pe2
    pi = n1 / (n1 + n2)
    return z_power(math.log(hr) * math.sqrt(d * pi * (1 - pi)), 1, 1, alpha, two_sided)


def hm(a, n1, n0):
    q1 = a / (2 - a)
    q2 = 2 * a * a / (1 + a)
    return (a * (1 - a) + (n1 - 1) * (q1 - a * a) + (n0 - 1) * (q2 - a * a)) / (n1 * n0)


def auc_power(a, a0, n1, n0, alpha, two_sided=True):
    return z_power(a - a0, math.sqrt(hm(a0, n1, n0)), math.sqrt(hm(a, n1, n0)), alpha, two_sided)


def solve_n1(f, target, lo=1.0001):
    """Continuous group-1 size at which power f(n1) equals the target."""
    return brentq(lambda n: f(n) - target, lo, 1e7, xtol=1e-12, rtol=1e-14)


out = []


def emit(name, values):
    body = ", ".join(repr(float(v)) for v in values)
    out.append(f"pub const {name}: [f64; {len(values)}] = [{body}];")


# Two means: (d, ratio, alpha, two_sided, nobs1 for power) -> power, and n1 for 0.8 / 0.9.
tt = TTestIndPower()
rows = []
for d, ratio, alpha, alt, n1 in [(0.5, 1.0, 0.05, "two-sided", 40), (0.3, 2.0, 0.05, "two-sided", 120), (0.8, 1.0, 0.01, "larger", 15), (0.2, 0.5, 0.05, "larger", 300)]:
    rows += [d, ratio, alpha, 1.0 if alt == "two-sided" else 0.0, n1,
             tt.power(d, n1, alpha, ratio=ratio, alternative=alt),
             tt.solve_power(d, None, alpha, 0.8, ratio=ratio, alternative=alt),
             tt.solve_power(d, None, alpha, 0.9, ratio=ratio, alternative=alt)]
emit("TWO_MEANS", rows)

# Paired / one sample (TTestPower): (d, alpha, two_sided, n) -> power, n for 0.8.
t1 = TTestPower()
rows = []
for d, alpha, alt, n in [(0.5, 0.05, "two-sided", 30), (0.25, 0.05, "two-sided", 90), (0.6, 0.025, "larger", 20)]:
    rows += [d, alpha, 1.0 if alt == "two-sided" else 0.0, n, t1.power(d, n, alpha, alternative=alt),
             t1.solve_power(d, None, alpha, 0.8, alternative=alt)]
emit("ONE_MEAN", rows)

# Two proportions, arcsine (statsmodels NormalIndPower with Cohen's h).
ni = NormalIndPower()
rows = []
for p1, p2, ratio, n1 in [(0.3, 0.45, 1.0, 100), (0.1, 0.05, 2.0, 400), (0.6, 0.75, 0.5, 150)]:
    h = proportion_effectsize(p2, p1)
    rows += [p1, p2, ratio, n1, ni.power(h, n1, 0.05, ratio=ratio), ni.solve_power(h, None, 0.05, 0.8, ratio=ratio)]
emit("PROP_ARCSINE", rows)

# Two proportions, pooled (Fleiss, no continuity correction).
rows = []
for p1, p2, ratio, n1 in [(0.3, 0.45, 1.0, 100), (0.1, 0.05, 2.0, 400), (0.6, 0.75, 0.5, 150)]:
    rows += [p1, p2, ratio, n1, pooled(p1, p2, n1, ratio * n1, 0.05),
             solve_n1(lambda n: pooled(p1, p2, n, ratio * n, 0.05), 0.8)]
emit("PROP_POOLED", rows)

# One proportion (score test).
rows = []
for p0, p1, n in [(0.5, 0.65, 80), (0.2, 0.12, 250)]:
    rows += [p0, p1, n, one_prop(p0, p1, n, 0.05), solve_n1(lambda m: one_prop(p0, p1, m, 0.05), 0.9)]
emit("ONE_PROP", rows)

# ANOVA (statsmodels FTestAnovaPower; nobs is the total).
fa = FTestAnovaPower()
rows = []
for f, k, n in [(0.25, 4, 80), (0.4, 3, 45), (0.1, 5, 600)]:
    rows += [f, k, n, fa.power(f, n, 0.05, k_groups=k), fa.solve_power(f, None, 0.05, 0.8, k_groups=k)]
emit("ANOVA", rows)

# Correlation (Fisher z).
rows = []
for r, r0, n in [(0.3, 0.0, 60), (0.5, 0.3, 120), (-0.2, 0.0, 150)]:
    rows += [r, r0, n, corr(r, r0, n, 0.05), solve_n1(lambda m: corr(r, r0, m, 0.05), 0.8, lo=3.0001)]
emit("CORRELATION", rows)

# Survival, Schoenfeld.
rows = []
for hr, pe1, pe2, ratio, n1 in [(0.7, 0.4, 0.3, 1.0, 300), (1.5, 0.2, 0.28, 2.0, 200)]:
    rows += [hr, pe1, pe2, ratio, n1, schoenfeld(hr, pe1, pe2, n1, ratio * n1, 0.05),
             solve_n1(lambda n: schoenfeld(hr, pe1, pe2, n, ratio * n, 0.05), 0.8)]
emit("SCHOENFELD", rows)

# Survival, Freedman (lifelines; one rejection region at alpha / 2). lifelines' groups are
# experimental (our group 2) and control (our group 1); its ratio is n_exp / n_con.
rows = []
for hr, pe1, pe2, ratio, n1 in [(0.7, 0.4, 0.3, 1.0, 300), (1.5, 0.2, 0.28, 2.0, 200)]:
    n_exp, n_con = sample_size_necessary_under_cph(0.8, ratio, pe2, pe1, hr, 0.05)
    rows += [hr, pe1, pe2, ratio, n1, power_under_cph(ratio * n1, n1, pe2, pe1, hr, 0.05), n_con, n_exp]
emit("FREEDMAN", rows)

# AUC (Hanley–McNeil).
rows = []
for a, a0, ratio, n1 in [(0.75, 0.5, 1.0, 30), (0.85, 0.75, 3.0, 60)]:
    rows += [a, a0, ratio, n1, auc_power(a, a0, n1, ratio * n1, 0.05),
             solve_n1(lambda n: auc_power(a, a0, n, ratio * n, 0.05), 0.8)]
emit("AUC", rows)

# Buderer: (se, sp, prev, w) -> n.
rows = []
for se, sp, prev, w in [(0.9, 0.85, 0.2, 0.05), (0.8, 0.95, 0.5, 0.07)]:
    z = norm.isf(0.025)
    rows += [se, sp, prev, w, max(z * z * se * (1 - se) / w ** 2 / prev, z * z * sp * (1 - sp) / w ** 2 / (1 - prev))]
emit("BUDERER", rows)

print("// Generated by reference/generate_power.py; do not edit by hand.")
print(f"// SciPy {scipy.__version__}, statsmodels {statsmodels.__version__}, lifelines {lifelines.__version__}.")
for line in out:
    print(line)
