use serde_json::Value;

/// A field and why its value cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanError {
    pub field: &'static str,
    pub reason: String,
}

pub fn field(field: &'static str, reason: impl Into<String>) -> PlanError {
    PlanError {
        field,
        reason: reason.into(),
    }
}

pub fn round(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

pub fn number(
    params: &Value,
    key: &'static str,
    default: f64,
    range: (f64, f64),
) -> Result<f64, PlanError> {
    let Some(v) = params.get(key).filter(|v| !v.is_null()) else {
        return Ok(default);
    };
    let n = v.as_f64().ok_or_else(|| field(key, "must be a number"))?;
    if n >= range.0 && n <= range.1 {
        Ok(n)
    } else {
        Err(field(
            key,
            format!("must be between {} and {}", range.0, range.1),
        ))
    }
}

pub fn choice(
    params: &Value,
    key: &'static str,
    allowed: &[&'static str],
) -> Result<&'static str, PlanError> {
    let Some(v) = params.get(key).filter(|v| !v.is_null()) else {
        return Ok(allowed[0]);
    };
    allowed
        .iter()
        .find(|a| v.as_str() == Some(a))
        .copied()
        .ok_or_else(|| field(key, format!("must be one of: {}", allowed.join(", "))))
}
