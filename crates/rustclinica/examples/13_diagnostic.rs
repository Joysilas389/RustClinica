//! Tutorial 13: diagnostic accuracy, ROC curves and agreement between raters and methods.
//! Run with: cargo run -p rustclinica --example 13_diagnostic

use rustclinica::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let study =
        Study::from_csv(&rustclinica::diagnostic_sample_dataset())?.id_columns(["patient_id"])?;

    // ANCHOR: accuracy
    let mut rapid = Analysis::diagnostic("rapid_test", "sepsis");
    rapid.prevalence = Some(0.10); // the emergency department's prevalence
    let stats = study.statistics([rapid.into()], Adjustment::None)?;
    let (_, acc) = &stats.accuracy()[0];
    for m in &acc.measures {
        match m.ci {
            Some((lo, hi)) => println!(
                "{:<28} {:.3} (95% CI {:.3} to {:.3})",
                m.name, m.value, lo, hi
            ),
            None => println!("{:<28} {:.3}", m.name, m.value),
        }
    }
    for m in &acc.at_prevalence {
        println!("{:<28} {:.3}", m.name, m.value);
    }
    // ANCHOR_END: accuracy

    // ANCHOR: roc
    let stats = study.statistics(
        [Analysis::roc(
            "sepsis",
            ["crp", "procalcitonin", "lactate_lab"],
        )],
        Adjustment::Holm,
    )?;
    let (_, roc) = &stats.rocs()[0];
    for m in &roc.markers {
        println!(
            "{:<14} AUC {:.3} (95% CI {:.3} to {:.3}); Youden threshold {} ({:.0}% / {:.0}%)",
            m.name,
            m.auc,
            m.ci.0,
            m.ci.1,
            m.youden_threshold,
            100.0 * m.youden_sensitivity,
            100.0 * m.youden_specificity
        );
    }
    for c in &roc.comparisons {
        println!(
            "{} vs {}: ΔAUC {:.3}, {}",
            c.a,
            c.b,
            c.difference.value,
            rustclinica::p_text("Holm-adjusted p", c.test.p_adjusted.unwrap())
        );
    }
    // ANCHOR_END: roc

    // ANCHOR: agreement
    let stats = study.statistics(
        [
            Analysis::kappa("triage_a", "triage_b", KappaWeights::Quadratic),
            Analysis::bland_altman("lactate_poc", "lactate_lab"),
            Analysis::icc(["resp_rate_1", "resp_rate_2", "resp_rate_3"]),
        ],
        Adjustment::None,
    )?;
    let (_, k) = &stats.kappas()[0];
    let (lo, hi) = k.kappa.ci.unwrap();
    println!(
        "{}: {:.3} (95% CI {lo:.3} to {hi:.3})",
        k.kappa.name, k.kappa.value
    );
    let (_, ba) = &stats.bland_altman()[0];
    println!(
        "Bias {:.3} mmol/L; limits of agreement {:.3} to {:.3}; proportional bias {}",
        ba.bias.value,
        ba.lower.value,
        ba.upper.value,
        rustclinica::p_text("p", ba.proportional_bias.p_value)
    );
    let (_, icc) = &stats.iccs()[0];
    let icc2 = &icc.rows[1];
    println!(
        "{} = {:.3} (95% CI {:.3} to {:.3}): {}",
        icc2.kind, icc2.value, icc2.ci.0, icc2.ci.1, icc2.description
    );
    // ANCHOR_END: agreement

    // ANCHOR: export
    let table = rustclinica::stats::diagnostic::render_diagnostic(acc, TableFormat::Html);
    assert!(table.contains("Sensitivity"));
    // ANCHOR_END: export

    assert!(roc.markers.iter().all(|m| m.auc > 0.7));
    assert!(k.kappa.value > 0.6 && icc2.value > 0.8);
    Ok(())
}
