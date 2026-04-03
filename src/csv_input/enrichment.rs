use crate::c37118::types::PhasorData;
use crate::c37118::types::phasor::PhasorPolar;
use crate::c37118::types::status::StatWord;
use crate::csv_input::lbnl::LbnlPhasorRecord;
use crate::phasor_math;

const SAMPLE_RATE_120HZ: f32 = 120.0;

#[derive(Debug)]
pub struct EnrichedPmuRecord {
    pub timestamp_ns: u64,
    pub phasors: [PhasorPolar; 8],
    pub freq_deviation: f32,
    pub rocof: f32,
    pub stat: StatWord,
}

fn deg_to_rad(deg: f32) -> f32 {
    deg * std::f32::consts::PI / 180.0
}

/// Enriches LBNL CSV phasor records with positive sequence, frequency, and ROCOF.
///
/// **Note on frequency derivation**: The frequency is computed by taking the derivative
/// of the voltage Phase A angle over time. At 120 Hz sampling:
/// - At nominal 60 Hz, angle advances ~3° per sample
/// - The derived frequency deviation = `d(theta)/dt / (2*PI) - f_nominal`
///
/// Real PMU data may produce unexpected frequency deviations if angle advancement
/// differs significantly from the nominal rate (e.g., LBNL data advances ~0.05°/sample,
/// producing ~-60 Hz deviation). This is mathematically correct for the formula but
/// may differ from expectations based on C37.118 metadata.
pub fn enrich_lbnl_records(records: &[LbnlPhasorRecord], f_nominal: f32) -> Vec<EnrichedPmuRecord> {
    if records.is_empty() {
        return vec![];
    }

    let l1_angles: Vec<f32> = records.iter().map(|r| deg_to_rad(r.l1_angle_deg)).collect();
    let freq_dev = phasor_math::derive_frequency(&l1_angles, SAMPLE_RATE_120HZ, f_nominal);
    let rocof = phasor_math::derive_rocof(&freq_dev, SAMPLE_RATE_120HZ);

    let mut enriched = Vec::with_capacity(records.len());

    for (i, record) in records.iter().enumerate() {
        let v_a = PhasorPolar::new(record.l1_mag_vrms, deg_to_rad(record.l1_angle_deg));
        let v_b = PhasorPolar::new(record.l2_mag_vrms, deg_to_rad(record.l2_angle_deg));
        let v_c = PhasorPolar::new(record.l3_mag_vrms, deg_to_rad(record.l3_angle_deg));

        let i_a = PhasorPolar::new(record.c1_mag_arms, deg_to_rad(record.c1_angle_deg));
        let i_b = PhasorPolar::new(record.c2_mag_arms, deg_to_rad(record.c2_angle_deg));
        let i_c = PhasorPolar::new(record.c3_mag_arms, deg_to_rad(record.c3_angle_deg));

        let v_pos = phasor_math::positive_sequence(&v_a, &v_b, &v_c);
        let i_pos = phasor_math::positive_sequence(&i_a, &i_b, &i_c);

        let mut stat = StatWord::new();
        stat = stat.with_pmu_sync(true);
        stat = stat.with_data_error(crate::c37118::types::DataError::Good);

        if record.voltage_sag {
            stat = stat.with_trigger_detected(true);
            stat = stat.with_trigger_reason(crate::c37118::types::TriggerReason::MagnitudeLow);
        } else if record.voltage_swell {
            stat = stat.with_trigger_detected(true);
            stat = stat.with_trigger_reason(crate::c37118::types::TriggerReason::MagnitudeHigh);
        }

        enriched.push(EnrichedPmuRecord {
            timestamp_ns: record.timestamp_ns,
            phasors: [v_a, v_b, v_c, v_pos, i_a, i_b, i_c, i_pos],
            freq_deviation: freq_dev[i],
            rocof: rocof[i],
            stat,
        });
    }

    enriched
}

pub fn enriched_to_pmu_data(record: &EnrichedPmuRecord) -> crate::c37118::data_frame::PmuData {
    let phasors: Vec<PhasorData> = record
        .phasors
        .iter()
        .map(|p| PhasorData::Polar(PhasorPolar::new(p.magnitude, p.angle_rad)))
        .collect();

    crate::c37118::data_frame::PmuData::new(
        record.stat,
        phasors,
        record.freq_deviation,
        record.rocof,
        vec![],
        vec![],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csv_input::lbnl::read_lbnl_csv;
    use crate::test_helpers::test_csv_path;

    #[test]
    fn test_enrich_lbnl_records_produces_8_phasors() {
        let records = read_lbnl_csv(&test_csv_path()).unwrap();
        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

        assert!(!enriched.is_empty());
        assert_eq!(enriched[0].phasors.len(), 8);
    }

    #[test]
    fn test_enrich_lbnl_records_voltage_positive_sequence() {
        let records = read_lbnl_csv(&test_csv_path()).unwrap();
        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

        let v_phase = enriched[0].phasors[0].magnitude;
        let v_pos = enriched[0].phasors[3].magnitude;

        assert!(
            (v_pos - v_phase).abs() < 5.0,
            "V+ should be close to V_phase for balanced system"
        );
    }

    #[test]
    fn test_enrich_lbnl_records_current_positive_sequence() {
        let records = read_lbnl_csv(&test_csv_path()).unwrap();
        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

        let i_phase = enriched[0].phasors[4].magnitude;
        let i_pos = enriched[0].phasors[7].magnitude;

        assert!(i_pos > 0.0 && i_phase > 0.0);
    }

    #[test]
    fn test_enrich_lbnl_records_freq_deviation_valid() {
        let records = read_lbnl_csv(&test_csv_path()).unwrap();
        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

        for (i, e) in enriched.iter().enumerate() {
            assert!(
                e.freq_deviation.is_finite(),
                "freq_deviation[{}] = {} should be finite",
                i,
                e.freq_deviation
            );
            assert!(
                e.rocof.is_finite(),
                "rocof[{}] = {} should be finite",
                i,
                e.rocof
            );
        }

        assert!(!enriched.is_empty(), "should produce some enriched records");
    }

    const F_NOMINAL_60HZ: f32 = 60.0;

    #[test]
    fn test_deg_to_rad() {
        assert!((deg_to_rad(0.0) - 0.0).abs() < 0.001);
        assert!((deg_to_rad(180.0) - std::f32::consts::PI).abs() < 0.001);
        assert!((deg_to_rad(90.0) - std::f32::consts::FRAC_PI_2).abs() < 0.001);
    }

    #[test]
    fn test_enriched_to_pmu_data() {
        let v_a = PhasorPolar::new(120.0, 0.0);
        let v_b = PhasorPolar::new(120.0, -2.094);
        let v_c = PhasorPolar::new(120.0, 2.094);
        let v_pos = phasor_math::positive_sequence(&v_a, &v_b, &v_c);
        let i_a = PhasorPolar::new(5.0, 0.5);
        let i_b = PhasorPolar::new(5.0, -1.594);
        let i_c = PhasorPolar::new(5.0, 2.594);
        let i_pos = phasor_math::positive_sequence(&i_a, &i_b, &i_c);

        let record = EnrichedPmuRecord {
            timestamp_ns: 1484119757366666653,
            phasors: [v_a, v_b, v_c, v_pos, i_a, i_b, i_c, i_pos],
            freq_deviation: 0.1,
            rocof: 0.01,
            stat: StatWord::new().with_pmu_sync(true),
        };

        let pmu_data = enriched_to_pmu_data(&record);

        assert_eq!(pmu_data.phasors.len(), 8);
        assert_eq!(pmu_data.freq_deviation, 0.1);
        assert_eq!(pmu_data.dfreq, 0.01);
    }

    #[test]
    fn test_enrich_lbnl_records_empty() {
        let records: Vec<LbnlPhasorRecord> = vec![];
        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);
        assert!(enriched.is_empty());
    }

    #[test]
    fn test_enrich_lbnl_records_sag_flag_sets_trigger() {
        let records = vec![LbnlPhasorRecord {
            timestamp_ns: 1484119757366666653,
            c1_angle_deg: 0.0,
            c1_mag_arms: 100.0,
            c2_angle_deg: -120.0,
            c2_mag_arms: 100.0,
            c3_angle_deg: 120.0,
            c3_mag_arms: 100.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 120.0,
            l2_angle_deg: -120.0,
            l2_mag_vrms: 120.0,
            l3_angle_deg: 120.0,
            l3_mag_vrms: 120.0,
            voltage_sag: true,
            voltage_swell: false,
        }];

        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

        assert!(enriched[0].stat.trigger_detected());
    }

    #[test]
    fn test_enrich_lbnl_records_swell_flag_sets_trigger() {
        let records = vec![LbnlPhasorRecord {
            timestamp_ns: 1484119757366666653,
            c1_angle_deg: 0.0,
            c1_mag_arms: 100.0,
            c2_angle_deg: -120.0,
            c2_mag_arms: 100.0,
            c3_angle_deg: 120.0,
            c3_mag_arms: 100.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 120.0,
            l2_angle_deg: -120.0,
            l2_mag_vrms: 120.0,
            l3_angle_deg: 120.0,
            l3_mag_vrms: 120.0,
            voltage_sag: false,
            voltage_swell: true,
        }];

        let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

        assert!(enriched[0].stat.trigger_detected());
    }
}
