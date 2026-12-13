"""Reference values for the rustclinica-stats diagnostic accuracy and agreement tests.

Development tool only (not used at runtime). Regenerate with:
    python3 crates/rustclinica-stats/reference/generate_diagnostic.py > crates/rustclinica-stats/src/reference_diagnostic.rs
Requires numpy, scipy, pandas, statsmodels and pingouin.
"""
import math

import numpy as np
import pandas as pd
import pingouin
import scipy
import statsmodels
import statsmodels.api as sm
from scipy import stats
from statsmodels.stats.inter_rater import cohens_kappa

# Deterministic synthetic data (no random generator, so Rust can rebuild it exactly).
N = 150
rows = []
for i in range(1, N + 1):
    u = [(math.sin(i * a) * b) % 1.0 for a, b in [(12.9898, 43758.5453), (78.233, 12345.6789), (39.425, 24634.6345), (93.989, 34567.8912), (51.17, 21345.917), (27.31, 31415.926)]]
    dis = 1 if u[0] < 0.35 else 0
    trop = round(5 + 20 * u[1] + (18 * u[2] if dis else 0), 0)  # integers: ties
    crp = round(10 + 60 * u[3] + (35 * u[1] if dis else 0) + 10 * u[2], 1)
    spo2 = round(97 - 2 * u[4] - (4 * u[2] if dis else 0), 1)
    rapid = 1 if (u[5] < (0.82 if dis else 0.12)) else 0
    ra = 1 + int(4 * u[2])  # ordinal 1..4
    rb = min(4, max(1, ra + (1 if u[4] > 0.8 else -1 if u[4] < 0.15 else 0)))
    ma = round(50 + 100 * u[1], 1)
    mb = round(ma * 0.97 + 2 + 8 * (u[3] - 0.5), 1)
    r1 = round(20 + 30 * u[3], 1)
    r2 = round(r1 + 10 * (u[5] - 0.4), 1)
    r3 = round(r1 + 12 * (u[4] - 0.5) + 1.5, 1)
    rows.append((dis, trop, crp, spo2, rapid, ra, rb, ma, mb, r1, r2, r3))
cols = ["dis", "trop", "crp", "spo2", "rapid", "ra", "rb", "ma", "mb", "r1", "r2", "r3"]
df = pd.DataFrame(rows, columns=cols)

out = {}
arrays = {f"DATA_{c.upper()}": df[c].values for c in cols}

# Diagnostic accuracy of the rapid test, and of troponin >= 20.
def two_by_two(test, ref):
    tp = int(((test == 1) & (ref == 1)).sum()); fp = int(((test == 1) & (ref == 0)).sum())
    fn = int(((test == 0) & (ref == 1)).sum()); tn = int(((test == 0) & (ref == 0)).sum())
    return tp, fp, fn, tn

def accuracy(prefix, test, ref):
    tp, fp, fn, tn = two_by_two(test, ref)
    vals, lo, hi = [], [], []
    for k, n in [(tp, tp + fn), (tn, tn + fp), (tp, tp + fp), (tn, tn + fn), (tp + tn, tp + fp + fn + tn), (tp + fn, tp + fp + fn + tn)]:
        ci = stats.binomtest(k, n).proportion_ci(method="exact")
        vals.append(k / n); lo.append(ci.low); hi.append(ci.high)
    z = stats.norm.ppf(0.975)
    sens, spec = tp / (tp + fn), tn / (tn + fp)
    for v, se in [(sens / (1 - spec), math.sqrt(1/tp - 1/(tp+fn) + 1/fp - 1/(fp+tn))),
                  ((1 - sens) / spec, math.sqrt(1/fn - 1/(tp+fn) + 1/tn - 1/(fp+tn))),
                  (tp * tn / (fp * fn), math.sqrt(1/tp + 1/fp + 1/fn + 1/tn))]:
        vals.append(v); lo.append(math.exp(math.log(v) - z * se)); hi.append(math.exp(math.log(v) + z * se))
    arrays[f"{prefix}_CELLS"] = np.array([tp, fp, fn, tn])
    arrays[f"{prefix}_VAL"] = np.array(vals)
    arrays[f"{prefix}_LO"] = np.array(lo)
    arrays[f"{prefix}_HI"] = np.array(hi)

accuracy("RAPID", df["rapid"].values, df["dis"].values)
accuracy("TROP", (df["trop"] >= 20).astype(int).values, df["dis"].values)

# ROC: AUC by Mann–Whitney; DeLong by the direct structural-component definition.
pos = df[df.dis == 1]; neg = df[df.dis == 0]
def psi(x, y):
    return (x[:, None] > y[None, :]).astype(float) + 0.5 * (x[:, None] == y[None, :])
markers = {"trop": 1, "crp": 1, "spo2": -1}
v10 = {}; v01 = {}
for name, sign in markers.items():
    x = sign * pos[name].values; y = sign * neg[name].values
    p = psi(x, y)
    v10[name] = p.mean(1); v01[name] = p.mean(0)
    auc = p.mean()
    u = stats.mannwhitneyu(x, y).statistic / (len(x) * len(y))
    assert abs(auc - u) < 1e-12
    out[f"AUC_{name.upper()}"] = auc
    out[f"AUC_SE_{name.upper()}"] = math.sqrt(np.var(v10[name], ddof=1) / len(x) + np.var(v01[name], ddof=1) / len(y))
m, n = len(pos), len(neg)
for a, b in [("trop", "crp"), ("trop", "spo2"), ("crp", "spo2")]:
    var = (np.var(v10[a], ddof=1) + np.var(v10[b], ddof=1) - 2 * np.cov(v10[a], v10[b])[0, 1]) / m \
        + (np.var(v01[a], ddof=1) + np.var(v01[b], ddof=1) - 2 * np.cov(v01[a], v01[b])[0, 1]) / n
    diff = out[f"AUC_{a.upper()}"] - out[f"AUC_{b.upper()}"]
    zz = diff / math.sqrt(var)
    out[f"DELONG_Z_{a.upper()}_{b.upper()}"] = zz
    out[f"DELONG_P_{a.upper()}_{b.upper()}"] = 2 * stats.norm.sf(abs(zz))
# Youden threshold for troponin (rule: >= t).
best = max(sorted(df.trop.unique()), key=lambda t: ((pos.trop >= t).mean() - (neg.trop >= t).mean(), -t))
out["YOUDEN_TROP"] = best

# Kappa (statsmodels), unweighted and weighted.
tab = pd.crosstab(df.ra, df.rb).reindex(index=[1, 2, 3, 4], columns=[1, 2, 3, 4], fill_value=0).values
for name, wt in [("KAPPA", None), ("KAPPA_LIN", "linear"), ("KAPPA_QUAD", "quadratic")]:
    r = cohens_kappa(tab, wt=wt)
    out[name] = r.kappa
    out[f"{name}_SE"] = r.std_kappa
    out[f"{name}_SE0"] = r.std_kappa0
    out[f"{name}_Z"] = r.z_value
    out[f"{name}_P"] = r.pvalue_two_sided

# Bland–Altman.
d = (df.ma - df.mb).values; mean = ((df.ma + df.mb) / 2).values
bias = d.mean(); sd = d.std(ddof=1); t = stats.t.ppf(0.975, N - 1); z = stats.norm.ppf(0.975)
out["BA_BIAS"] = bias; out["BA_SD"] = sd
out["BA_BIAS_LO"] = bias - t * sd / math.sqrt(N)
out["BA_LOWER"] = bias - z * sd; out["BA_UPPER"] = bias + z * sd
out["BA_UPPER_HI"] = bias + z * sd + t * sd * math.sqrt(3 / N)
ols = sm.OLS(d, sm.add_constant(mean)).fit()
out["BA_SLOPE"] = ols.params[1]; out["BA_SLOPE_P"] = ols.pvalues[1]
out["BA_SW_W"], out["BA_SW_P"] = stats.shapiro(d)
rel = 100 * d / mean
out["BA_REL_BIAS"] = rel.mean(); out["BA_REL_SD"] = rel.std(ddof=1)

# ICC (pingouin; its intervals are rounded to 2 decimals, so the full intervals are computed
# here with the same McGraw–Wong formulas).
long = df[["r1", "r2", "r3"]].reset_index().melt(id_vars="index", var_name="rater", value_name="score")
icc = pingouin.intraclass_corr(long, targets="index", raters="rater", ratings="score").set_index("Type")
order = ["ICC(1,1)", "ICC(A,1)", "ICC(C,1)", "ICC(1,k)", "ICC(A,k)", "ICC(C,k)"]
arrays["ICC_VAL"] = icc.loc[order, "ICC"].values
arrays["ICC_F"] = icc.loc[order, "F"].values
arrays["ICC_P"] = icc.loc[order, "pval"].values
arrays["ICC_DF2"] = icc.loc[order, "df2"].values
arrays["ICC_CI_LO_ROUNDED"] = np.array([c[0] for c in icc.loc[order, "CI95"]])
arrays["ICC_CI_HI_ROUNDED"] = np.array([c[1] for c in icc.loc[order, "CI95"]])

out["F_Q1"] = stats.f.ppf(0.975, 149, 298)
out["F_Q2"] = stats.f.ppf(0.975, 37.6, 149)
out["F_Q3"] = stats.f.ppf(0.025, 3, 12.5)

print(f"// Generated by reference/generate_diagnostic.py with statsmodels {statsmodels.__version__}, pingouin {pingouin.__version__}, SciPy {scipy.__version__}. Do not edit.")
for k, v in out.items():
    print(f"pub const {k}: f64 = {float(v)!r};")
for k, v in arrays.items():
    vals = ", ".join(repr(float(x)) for x in v)
    print(f"pub const {k}: [f64; {len(v)}] = [{vals}];")
