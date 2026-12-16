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

# ---- Normalisation: plate median centring, half-minimum imputation, plate R² ----
plate <- factor(fx$plate)
centred <- apply(X, 2, function(v) {
  pm <- ave(v, plate, FUN = function(u) median(u, na.rm = TRUE))
  v - pm + median(v, na.rm = TRUE)
})
halfmin <- apply(X, 2, function(v) { v[is.na(v)] <- min(v, na.rm = TRUE) - 1; v })
r2 <- apply(X, 2, function(v) summary(lm(v ~ plate))$r.squared)
norm <- list(
  centred = unname(as.vector(t(centred))),   # row-major, NA as null
  half_min = unname(as.vector(t(halfmin))),
  plate_r_squared = unname(r2)
)
write_json(norm, file.path(dir, "normalise.json"), digits = NA, auto_unbox = TRUE,
           na = "null", pretty = FALSE)
cat("wrote", file.path(dir, "normalise.json"), "\n")

# ---- Association: per-protein glm (logistic) and lm, BH and Bonferroni ----
assoc <- function(kind) {
  rows <- lapply(prot, function(p) {
    ok <- !is.na(fx[[p]])
    df <- fx[ok, ]
    df$z <- as.numeric(scale(df[[p]]))
    df$plate <- factor(df$plate)
    if (kind == "logistic") {
      m <- glm(gdm ~ z + age + bmi + parity + plate, family = binomial, data = df,
               control = glm.control(epsilon = 1e-12, maxit = 100))
      s <- summary(m)$coefficients["z", ]
      ci <- s[1] + c(-1, 1) * qnorm(0.975) * s[2]
    } else if (kind == "linear") {
      m <- lm(glucose_1h ~ z + age + bmi + plate, data = df)
      s <- summary(m)$coefficients["z", ]
      ci <- unname(confint(m)["z", ])
    } else {
      m <- lm(z ~ bmi + age + plate, data = df)
      s <- summary(m)$coefficients["bmi", ]
      ci <- unname(confint(m)["bmi", ])
    }
    c(estimate = unname(s[1]), se = unname(s[2]), p = unname(s[4]), lo = ci[1], hi = ci[2],
      n = sum(ok))
  })
  r <- do.call(rbind, rows)
  list(estimate = unname(r[, "estimate"]), se = unname(r[, "se"]), p = unname(r[, "p"]),
       ci_low = unname(r[, "lo"]), ci_high = unname(r[, "hi"]), n = unname(r[, "n"]),
       q = p.adjust(r[, "p"], "BH"), bonferroni = p.adjust(r[, "p"], "bonferroni"))
}
association <- list(logistic = assoc("logistic"), linear = assoc("linear"),
                    reverse = assoc("reverse"))
write_json(association, file.path(dir, "association.json"), digits = NA, auto_unbox = TRUE,
           pretty = FALSE)
cat("wrote", file.path(dir, "association.json"), "\n")
