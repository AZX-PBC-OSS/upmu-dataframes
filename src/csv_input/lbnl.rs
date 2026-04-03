use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LbnlError {
    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),
    #[error("Invalid header: {0}")]
    InvalidHeader(String),
    #[error("Failed to parse field: {0}")]
    ParseError(String),
}

pub struct LbnlPhasorRecord {
    pub timestamp_ns: u64,
    pub c1_angle_deg: f32,
    pub c1_mag_arms: f32,
    pub c2_angle_deg: f32,
    pub c2_mag_arms: f32,
    pub c3_angle_deg: f32,
    pub c3_mag_arms: f32,
    pub l1_angle_deg: f32,
    pub l1_mag_vrms: f32,
    pub l2_angle_deg: f32,
    pub l2_mag_vrms: f32,
    pub l3_angle_deg: f32,
    pub l3_mag_vrms: f32,
    pub voltage_sag: bool,
    pub voltage_swell: bool,
}

fn parse_bool(s: &str) -> Result<bool, LbnlError> {
    match s.trim().to_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(LbnlError::ParseError(format!("invalid bool: {}", s))),
    }
}

pub fn validate_lbnl_header(headers: &csv::StringRecord) -> Result<(), LbnlError> {
    const MIN_COLUMNS: usize = 24;
    const EXPECTED_BASE: [&str; 24] = [
        "",
        "C1-Ang [Deg]",
        "C1-Mag [Arms]",
        "C2-Ang [Deg]",
        "C2-Mag [Arms]",
        "C3-Ang [Deg]",
        "C3-Mag [Arms]",
        "L1-Ang [Deg]",
        "L1-Mag [Vrms]",
        "L2-Ang [Deg]",
        "L2-Mag [Vrms]",
        "L3-Ang [Deg]",
        "L3-Mag [Vrms]",
        "Active-Power-1 [W]",
        "Reactive-Power-1 [VAR]",
        "Apparent-Power-1 [VA]",
        "Active-Power-2 [W]",
        "Reactive-Power-2 [VAR]",
        "Apparent-Power-2 [VA]",
        "Active-Power-3 [W]",
        "Reactive-Power-3 [VAR]",
        "Apparent-Power-3 [VA]",
        "Voltage-Sag [-]",
        "Voltage-Swell [-]",
    ];

    if headers.len() < MIN_COLUMNS {
        return Err(LbnlError::InvalidHeader(format!(
            "expected at least {} columns, got {}",
            MIN_COLUMNS,
            headers.len()
        )));
    }

    for (i, expected) in EXPECTED_BASE.iter().enumerate() {
        let actual = headers.get(i).unwrap_or("");
        if actual != *expected {
            return Err(LbnlError::InvalidHeader(format!(
                "column {}: expected '{}', got '{}'",
                i, expected, actual
            )));
        }
    }

    Ok(())
}

fn parse_field<T: std::str::FromStr>(
    record: &csv::StringRecord,
    idx: usize,
    name: &str,
) -> Result<T, LbnlError>
where
    <T as std::str::FromStr>::Err: std::fmt::Debug,
{
    record
        .get(idx)
        .ok_or_else(|| LbnlError::ParseError(format!("missing {}", name)))?
        .parse()
        .map_err(|e| LbnlError::ParseError(format!("{}: {:?}", name, e)))
}

fn validate_phasor_values(record: &LbnlPhasorRecord) -> Result<(), LbnlError> {
    let check_mag = |mag: f32, name: &str| -> Result<(), LbnlError> {
        if !mag.is_finite() {
            return Err(LbnlError::ParseError(format!("{} is not finite", name)));
        }
        if mag < 0.0 {
            return Err(LbnlError::ParseError(format!("{} is negative", name)));
        }
        Ok(())
    };

    check_mag(record.c1_mag_arms, "C1-Mag")?;
    check_mag(record.c2_mag_arms, "C2-Mag")?;
    check_mag(record.c3_mag_arms, "C3-Mag")?;
    check_mag(record.l1_mag_vrms, "L1-Mag")?;
    check_mag(record.l2_mag_vrms, "L2-Mag")?;
    check_mag(record.l3_mag_vrms, "L3-Mag")?;

    let check_angle = |ang: f32, name: &str| -> Result<(), LbnlError> {
        if !ang.is_finite() {
            return Err(LbnlError::ParseError(format!("{} is not finite", name)));
        }
        Ok(())
    };

    check_angle(record.c1_angle_deg, "C1-Ang")?;
    check_angle(record.c2_angle_deg, "C2-Ang")?;
    check_angle(record.c3_angle_deg, "C3-Ang")?;
    check_angle(record.l1_angle_deg, "L1-Ang")?;
    check_angle(record.l2_angle_deg, "L2-Ang")?;
    check_angle(record.l3_angle_deg, "L3-Ang")?;

    Ok(())
}

fn parse_record(record: &csv::StringRecord) -> Result<LbnlPhasorRecord, LbnlError> {
    let parsed = LbnlPhasorRecord {
        timestamp_ns: parse_field(record, 0, "timestamp")?,
        c1_angle_deg: parse_field(record, 1, "C1-Ang")?,
        c1_mag_arms: parse_field(record, 2, "C1-Mag")?,
        c2_angle_deg: parse_field(record, 3, "C2-Ang")?,
        c2_mag_arms: parse_field(record, 4, "C2-Mag")?,
        c3_angle_deg: parse_field(record, 5, "C3-Ang")?,
        c3_mag_arms: parse_field(record, 6, "C3-Mag")?,
        l1_angle_deg: parse_field(record, 7, "L1-Ang")?,
        l1_mag_vrms: parse_field(record, 8, "L1-Mag")?,
        l2_angle_deg: parse_field(record, 9, "L2-Ang")?,
        l2_mag_vrms: parse_field(record, 10, "L2-Mag")?,
        l3_angle_deg: parse_field(record, 11, "L3-Ang")?,
        l3_mag_vrms: parse_field(record, 12, "L3-Mag")?,
        voltage_sag: parse_bool(
            record
                .get(22)
                .ok_or_else(|| LbnlError::ParseError("missing Voltage-Sag".into()))?,
        )?,
        voltage_swell: parse_bool(
            record
                .get(23)
                .ok_or_else(|| LbnlError::ParseError("missing Voltage-Swell".into()))?,
        )?,
    };

    validate_phasor_values(&parsed)?;
    Ok(parsed)
}

pub fn read_lbnl_csv(path: &Path) -> Result<Vec<LbnlPhasorRecord>, LbnlError> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path)?;

    let headers = reader.headers()?;
    validate_lbnl_header(headers)?;

    let mut records = Vec::new();
    for result in reader.records() {
        let record = result?;
        records.push(parse_record(&record)?);
    }

    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::test_csv_path;

    #[test]
    fn test_validate_lbnl_header_valid() {
        let headers = csv::StringRecord::from(vec![
            "",
            "C1-Ang [Deg]",
            "C1-Mag [Arms]",
            "C2-Ang [Deg]",
            "C2-Mag [Arms]",
            "C3-Ang [Deg]",
            "C3-Mag [Arms]",
            "L1-Ang [Deg]",
            "L1-Mag [Vrms]",
            "L2-Ang [Deg]",
            "L2-Mag [Vrms]",
            "L3-Ang [Deg]",
            "L3-Mag [Vrms]",
            "Active-Power-1 [W]",
            "Reactive-Power-1 [VAR]",
            "Apparent-Power-1 [VA]",
            "Active-Power-2 [W]",
            "Reactive-Power-2 [VAR]",
            "Apparent-Power-2 [VA]",
            "Active-Power-3 [W]",
            "Reactive-Power-3 [VAR]",
            "Apparent-Power-3 [VA]",
            "Voltage-Sag [-]",
            "Voltage-Swell [-]",
        ]);
        assert!(validate_lbnl_header(&headers).is_ok());
    }

    #[test]
    fn test_validate_lbnl_header_invalid() {
        let headers = csv::StringRecord::from(vec!["Wrong", "Columns"]);
        assert!(validate_lbnl_header(&headers).is_err());
    }

    #[test]
    fn test_parse_bool() {
        assert!(parse_bool("True").unwrap());
        assert!(parse_bool("true").unwrap());
        assert!(!parse_bool("False").unwrap());
        assert!(!parse_bool("false").unwrap());
    }

    #[test]
    fn test_parse_bool_invalid() {
        assert!(parse_bool("invalid").is_err());
    }

    #[test]
    fn test_validate_phasor_values_negative_magnitude() {
        let record = LbnlPhasorRecord {
            timestamp_ns: 1,
            c1_angle_deg: 0.0,
            c1_mag_arms: -1.0,
            c2_angle_deg: 0.0,
            c2_mag_arms: 1.0,
            c3_angle_deg: 0.0,
            c3_mag_arms: 1.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 1.0,
            l2_angle_deg: 0.0,
            l2_mag_vrms: 1.0,
            l3_angle_deg: 0.0,
            l3_mag_vrms: 1.0,
            voltage_sag: false,
            voltage_swell: false,
        };
        assert!(validate_phasor_values(&record).is_err());
    }

    #[test]
    fn test_validate_phasor_values_nan_magnitude() {
        let record = LbnlPhasorRecord {
            timestamp_ns: 1,
            c1_angle_deg: 0.0,
            c1_mag_arms: f32::NAN,
            c2_angle_deg: 0.0,
            c2_mag_arms: 1.0,
            c3_angle_deg: 0.0,
            c3_mag_arms: 1.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 1.0,
            l2_angle_deg: 0.0,
            l2_mag_vrms: 1.0,
            l3_angle_deg: 0.0,
            l3_mag_vrms: 1.0,
            voltage_sag: false,
            voltage_swell: false,
        };
        assert!(validate_phasor_values(&record).is_err());
    }

    #[test]
    fn test_validate_phasor_values_inf_magnitude() {
        let record = LbnlPhasorRecord {
            timestamp_ns: 1,
            c1_angle_deg: 0.0,
            c1_mag_arms: f32::INFINITY,
            c2_angle_deg: 0.0,
            c2_mag_arms: 1.0,
            c3_angle_deg: 0.0,
            c3_mag_arms: 1.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 1.0,
            l2_angle_deg: 0.0,
            l2_mag_vrms: 1.0,
            l3_angle_deg: 0.0,
            l3_mag_vrms: 1.0,
            voltage_sag: false,
            voltage_swell: false,
        };
        assert!(validate_phasor_values(&record).is_err());
    }

    #[test]
    fn test_validate_phasor_values_nan_angle() {
        let record = LbnlPhasorRecord {
            timestamp_ns: 1,
            c1_angle_deg: f32::NAN,
            c1_mag_arms: 1.0,
            c2_angle_deg: 0.0,
            c2_mag_arms: 1.0,
            c3_angle_deg: 0.0,
            c3_mag_arms: 1.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 1.0,
            l2_angle_deg: 0.0,
            l2_mag_vrms: 1.0,
            l3_angle_deg: 0.0,
            l3_mag_vrms: 1.0,
            voltage_sag: false,
            voltage_swell: false,
        };
        assert!(validate_phasor_values(&record).is_err());
    }

    #[test]
    fn test_validate_phasor_values_valid() {
        let record = LbnlPhasorRecord {
            timestamp_ns: 1,
            c1_angle_deg: 0.0,
            c1_mag_arms: 1.0,
            c2_angle_deg: -120.0,
            c2_mag_arms: 1.0,
            c3_angle_deg: 120.0,
            c3_mag_arms: 1.0,
            l1_angle_deg: 0.0,
            l1_mag_vrms: 120.0,
            l2_angle_deg: -120.0,
            l2_mag_vrms: 120.0,
            l3_angle_deg: 120.0,
            l3_mag_vrms: 120.0,
            voltage_sag: false,
            voltage_swell: false,
        };
        assert!(validate_phasor_values(&record).is_ok());
    }

    #[test]
    fn test_read_lbnl_csv_first_five_rows() {
        let path = test_csv_path();
        let records = read_lbnl_csv(&path).unwrap();

        assert!(!records.is_empty());

        let first = &records[0];
        assert_eq!(first.timestamp_ns, 1484119757366666653);
        assert!((first.c1_angle_deg - 121.471_65).abs() < 0.01);
        assert!((first.c1_mag_arms - 149.353_68).abs() < 0.01);
        assert!((first.l1_angle_deg - 113.818_7).abs() < 0.01);
        assert!((first.l1_mag_vrms - 288.803_65).abs() < 0.01);
        assert!(!first.voltage_sag);
        assert!(!first.voltage_swell);

        let fifth = &records[4];
        assert_eq!(fifth.timestamp_ns, 1484119757399999985);
    }

    #[test]
    fn test_read_lbnl_csv_all_rows_have_required_fields() {
        let path = test_csv_path();
        let records = read_lbnl_csv(&path).unwrap();

        for (i, r) in records.iter().enumerate() {
            assert!(r.c1_mag_arms > 0.0, "row {}: c1_mag should be positive", i);
            assert!(r.l1_mag_vrms > 0.0, "row {}: l1_mag should be positive", i);
        }
    }
}
