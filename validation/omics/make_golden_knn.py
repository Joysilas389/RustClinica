"""Golden values for kNN imputation, from scikit-learn's KNNImputer.

Not run in CI. From the repository root:
    python3 -I validation/omics/make_golden_knn.py
Fits KNNImputer(n_neighbors=5) on the first 80 fixture samples and imputes all 120; writes
crates/rustclinica-omics/tests/golden/knn.json (row-major, null where nothing was missing).
"""
import csv
import json
import math

import numpy as np
import sklearn
from sklearn.impute import KNNImputer

DIR = "crates/rustclinica-omics/tests/golden"
with open(f"{DIR}/fixture.csv", newline="") as fh:
    rows = list(csv.reader(fh))
header, body = rows[0], rows[1:]
cols = [i for i, h in enumerate(header) if h.startswith("OID")]
X = np.array([[float(r[i]) if r[i] != "" else math.nan for i in cols] for r in body])
imp = KNNImputer(n_neighbors=5).fit(X[:80])
Y = imp.transform(X)
out = [None if not math.isnan(x) else float(y) for x, y in zip(X.ravel(), Y.ravel())]
with open(f"{DIR}/knn.json", "w") as fh:
    json.dump({"sklearn_version": sklearn.__version__, "k": 5, "train_rows": 80, "imputed": out}, fh)
print("wrote", f"{DIR}/knn.json")
