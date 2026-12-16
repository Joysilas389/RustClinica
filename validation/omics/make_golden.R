# Golden reference values for rustclinica-omics, computed with R.
#
# Not run in CI. Re-run after changing the fixture or a validated method, from the repository
# root:
#   cargo run -p rustclinica-omics --example make_fixture
#   Rscript validation/omics/make_golden.R
# Output: crates/rustclinica-omics/tests/golden/*.json, compared by
# crates/rustclinica-omics/tests/golden.rs with the tolerances documented there.
#
# Packages: jsonlite (all sections) and, in later sections, glmnet, pROC, limma, sva.

suppressPackageStartupMessages(library(jsonlite))
dir <- "crates/rustclinica-omics/tests/golden"
fx <- read.csv(file.path(dir, "fixture.csv"), check.names = FALSE, stringsAsFactors = FALSE)
prot <- grep("^OID", names(fx), value = TRUE)
X <- as.matrix(fx[, prot])
out <- list(r_version = R.version.string)

# ---- QC: PCA of the mean-imputed, scaled matrix; per-sample median and IQR (type 7) ----
Xi <- apply(X, 2, function(v) { v[is.na(v)] <- mean(v, na.rm = TRUE); v })
pc <- prcomp(Xi, center = TRUE, scale. = TRUE)
ve <- pc$sdev^2 / sum(pc$sdev^2)
qc <- list(
  sdev = unname(pc$sdev[1:2]),
  variance_explained = unname(ve[1:2]),
  pc1 = unname(pc$x[, 1]),
  pc2 = unname(pc$x[, 2]),
  median = unname(apply(X, 1, median, na.rm = TRUE)),
  iqr = unname(apply(X, 1, IQR, na.rm = TRUE))
)
write_json(qc, file.path(dir, "qc.json"), digits = NA, auto_unbox = TRUE, pretty = TRUE)
cat("wrote", file.path(dir, "qc.json"), "\n")
