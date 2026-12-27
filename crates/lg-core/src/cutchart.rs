use serde::{Deserialize, Serialize};

/// Single fiber-laser material cutting parameter entry from the embedded offline chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CutChartEntry {
    pub power_kw: u32,
    pub material: &'static str,
    pub thickness_mm: f64,
    pub assist_gas: &'static str,
    pub pressure_bar: f64,
    pub pierce_dwell_s: f64,
    pub feedrate_mm_min: f64,
    pub kerf_width_mm: f64,
}

/// Embedded baseline industrial fiber-laser cut chart (6 kW & 30 kW, 1 mm – 25 mm).
///
/// Reference starting baselines for shop-floor offline lookup when no network or AI is available.
/// Always verify focal offset and nozzle condition on a test coupon before production cuts.
pub const EMBEDDED_CUT_CHART: &[CutChartEntry] = &[
    // --- Mild Steel (6 kW) ---
    CutChartEntry {
        power_kw: 6,
        material: "Mild Steel",
        thickness_mm: 1.0,
        assist_gas: "Air",
        pressure_bar: 10.0,
        pierce_dwell_s: 0.05,
        feedrate_mm_min: 38_000.0,
        kerf_width_mm: 0.14,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Mild Steel",
        thickness_mm: 3.0,
        assist_gas: "Air",
        pressure_bar: 12.0,
        pierce_dwell_s: 0.15,
        feedrate_mm_min: 14_500.0,
        kerf_width_mm: 0.18,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Mild Steel",
        thickness_mm: 6.0,
        assist_gas: "O2",
        pressure_bar: 0.8,
        pierce_dwell_s: 0.30,
        feedrate_mm_min: 4_200.0,
        kerf_width_mm: 0.22,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Mild Steel",
        thickness_mm: 10.0,
        assist_gas: "O2",
        pressure_bar: 0.7,
        pierce_dwell_s: 0.55,
        feedrate_mm_min: 2_300.0,
        kerf_width_mm: 0.26,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Mild Steel",
        thickness_mm: 16.0,
        assist_gas: "O2",
        pressure_bar: 0.65,
        pierce_dwell_s: 0.90,
        feedrate_mm_min: 1_250.0,
        kerf_width_mm: 0.34,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Mild Steel",
        thickness_mm: 20.0,
        assist_gas: "O2",
        pressure_bar: 0.60,
        pierce_dwell_s: 1.30,
        feedrate_mm_min: 850.0,
        kerf_width_mm: 0.40,
    },
    // --- Mild Steel (30 kW) ---
    CutChartEntry {
        power_kw: 30,
        material: "Mild Steel",
        thickness_mm: 3.0,
        assist_gas: "Air",
        pressure_bar: 14.0,
        pierce_dwell_s: 0.05,
        feedrate_mm_min: 52_000.0,
        kerf_width_mm: 0.20,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Mild Steel",
        thickness_mm: 6.0,
        assist_gas: "Air",
        pressure_bar: 14.0,
        pierce_dwell_s: 0.12,
        feedrate_mm_min: 24_000.0,
        kerf_width_mm: 0.25,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Mild Steel",
        thickness_mm: 12.0,
        assist_gas: "N2",
        pressure_bar: 14.0,
        pierce_dwell_s: 0.25,
        feedrate_mm_min: 11_500.0,
        kerf_width_mm: 0.32,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Mild Steel",
        thickness_mm: 20.0,
        assist_gas: "O2",
        pressure_bar: 0.65,
        pierce_dwell_s: 0.55,
        feedrate_mm_min: 3_400.0,
        kerf_width_mm: 0.42,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Mild Steel",
        thickness_mm: 25.0,
        assist_gas: "O2",
        pressure_bar: 0.60,
        pierce_dwell_s: 0.80,
        feedrate_mm_min: 2_400.0,
        kerf_width_mm: 0.48,
    },
    // --- Stainless 304 (6 kW) ---
    CutChartEntry {
        power_kw: 6,
        material: "Stainless 304",
        thickness_mm: 1.0,
        assist_gas: "N2",
        pressure_bar: 11.0,
        pierce_dwell_s: 0.05,
        feedrate_mm_min: 36_000.0,
        kerf_width_mm: 0.15,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Stainless 304",
        thickness_mm: 3.0,
        assist_gas: "N2",
        pressure_bar: 13.0,
        pierce_dwell_s: 0.15,
        feedrate_mm_min: 13_000.0,
        kerf_width_mm: 0.20,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Stainless 304",
        thickness_mm: 6.0,
        assist_gas: "N2",
        pressure_bar: 15.0,
        pierce_dwell_s: 0.35,
        feedrate_mm_min: 4_500.0,
        kerf_width_mm: 0.26,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Stainless 304",
        thickness_mm: 12.0,
        assist_gas: "N2",
        pressure_bar: 16.0,
        pierce_dwell_s: 0.80,
        feedrate_mm_min: 1_400.0,
        kerf_width_mm: 0.36,
    },
    // --- Stainless 304 (30 kW) ---
    CutChartEntry {
        power_kw: 30,
        material: "Stainless 304",
        thickness_mm: 3.0,
        assist_gas: "N2",
        pressure_bar: 14.0,
        pierce_dwell_s: 0.05,
        feedrate_mm_min: 50_000.0,
        kerf_width_mm: 0.22,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Stainless 304",
        thickness_mm: 10.0,
        assist_gas: "N2",
        pressure_bar: 16.0,
        pierce_dwell_s: 0.20,
        feedrate_mm_min: 13_500.0,
        kerf_width_mm: 0.34,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Stainless 304",
        thickness_mm: 20.0,
        assist_gas: "N2",
        pressure_bar: 18.0,
        pierce_dwell_s: 0.55,
        feedrate_mm_min: 4_200.0,
        kerf_width_mm: 0.45,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Stainless 304",
        thickness_mm: 25.0,
        assist_gas: "N2",
        pressure_bar: 18.0,
        pierce_dwell_s: 0.85,
        feedrate_mm_min: 2_600.0,
        kerf_width_mm: 0.52,
    },
    // --- Aluminum 5052/6061 (6 kW) ---
    CutChartEntry {
        power_kw: 6,
        material: "Aluminum 5052/6061",
        thickness_mm: 1.5,
        assist_gas: "N2",
        pressure_bar: 12.0,
        pierce_dwell_s: 0.08,
        feedrate_mm_min: 28_000.0,
        kerf_width_mm: 0.16,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Aluminum 5052/6061",
        thickness_mm: 3.0,
        assist_gas: "N2",
        pressure_bar: 14.0,
        pierce_dwell_s: 0.18,
        feedrate_mm_min: 12_500.0,
        kerf_width_mm: 0.22,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Aluminum 5052/6061",
        thickness_mm: 6.0,
        assist_gas: "N2",
        pressure_bar: 16.0,
        pierce_dwell_s: 0.40,
        feedrate_mm_min: 4_000.0,
        kerf_width_mm: 0.28,
    },
    CutChartEntry {
        power_kw: 6,
        material: "Aluminum 5052/6061",
        thickness_mm: 12.0,
        assist_gas: "N2",
        pressure_bar: 18.0,
        pierce_dwell_s: 0.90,
        feedrate_mm_min: 1_200.0,
        kerf_width_mm: 0.38,
    },
    // --- Aluminum 5052/6061 (30 kW) ---
    CutChartEntry {
        power_kw: 30,
        material: "Aluminum 5052/6061",
        thickness_mm: 3.0,
        assist_gas: "N2",
        pressure_bar: 14.0,
        pierce_dwell_s: 0.06,
        feedrate_mm_min: 48_000.0,
        kerf_width_mm: 0.24,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Aluminum 5052/6061",
        thickness_mm: 10.0,
        assist_gas: "N2",
        pressure_bar: 16.0,
        pierce_dwell_s: 0.22,
        feedrate_mm_min: 12_500.0,
        kerf_width_mm: 0.36,
    },
    CutChartEntry {
        power_kw: 30,
        material: "Aluminum 5052/6061",
        thickness_mm: 20.0,
        assist_gas: "N2",
        pressure_bar: 18.0,
        pierce_dwell_s: 0.65,
        feedrate_mm_min: 3_600.0,
        kerf_width_mm: 0.48,
    },
];

/// Query the embedded offline cut-chart by power class (`6` or `30` kW), material substring,
/// and optional target thickness in millimeters.
///
/// When `thickness_mm` is `Some(target)`, returns exact matches (within `0.25 mm`) if available,
/// or the closest bracketing entry/entries so the operator has an immediate reference.
#[must_use]
pub fn query_cut_chart(
    power_kw: u32,
    material: &str,
    thickness_mm: Option<f64>,
) -> Vec<CutChartEntry> {
    let needle = material.trim().to_ascii_lowercase();
    let mut matches: Vec<CutChartEntry> = EMBEDDED_CUT_CHART
        .iter()
        .filter(|e| {
            e.power_kw == power_kw
                && (needle.is_empty() || e.material.to_ascii_lowercase().contains(&needle))
        })
        .cloned()
        .collect();

    if let Some(target) = thickness_mm {
        let exact: Vec<CutChartEntry> = matches
            .iter()
            .filter(|e| (e.thickness_mm - target).abs() <= 0.25)
            .cloned()
            .collect();
        if !exact.is_empty() {
            return exact;
        }
        matches.sort_by(|a, b| {
            let da = (a.thickness_mm - target).abs();
            let db = (b.thickness_mm - target).abs();
            da.total_cmp(&db)
        });
        matches.truncate(2);
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_6kw_and_30kw_materials_offline() {
        let ms_6 = query_cut_chart(6, "mild", Some(6.0));
        assert_eq!(ms_6.len(), 1);
        assert_eq!(ms_6[0].assist_gas, "O2");
        assert_eq!(ms_6[0].thickness_mm, 6.0);

        let ss_30 = query_cut_chart(30, "304", None);
        assert!(ss_30.len() >= 4);
        assert!(ss_30.iter().all(|e| e.power_kw == 30));

        // Non-exact thickness returns nearest bracketing entries.
        let al_6 = query_cut_chart(6, "6061", Some(4.5));
        assert_eq!(al_6.len(), 2);
    }
}
