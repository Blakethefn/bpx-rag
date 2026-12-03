use anyhow::{bail, Context, Result};
use chrono::DateTime;
use serde_json::Value;

use crate::usagewatch::board::Window;

pub fn as_f64(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

pub fn as_unix(value: &Value) -> Option<i64> {
    if value.is_null() {
        return None;
    }
    let raw = if let Some(number) = value.as_i64() {
        number
    } else if let Some(number) = value.as_u64() {
        i64::try_from(number).ok()?
    } else if let Some(number) = as_f64(value) {
        number as i64
    } else if let Some(text) = value.as_str() {
        if let Ok(number) = text.parse::<i64>() {
            number
        } else {
            return DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|time| time.timestamp());
        }
    } else {
        return None;
    };
    Some(if raw.abs() >= 1_000_000_000_000 {
        raw / 1000
    } else {
        raw
    })
}

pub fn service_windows(value: &Value) -> Option<Vec<Window>> {
    let items = value.get("windows")?.as_array()?;
    let mut windows = Vec::new();
    for item in items {
        windows.push(Window {
            name: item.get("name")?.as_str()?.to_string(),
            used_pct: item.get("used_pct").and_then(as_f64)?,
            resets_at: item.get("resets_at").and_then(as_unix),
            window_minutes: item.get("window_minutes").and_then(Value::as_i64),
        });
    }
    Some(windows)
}

pub fn claude_windows(value: &Value) -> Result<Vec<Window>> {
    if let Some(windows) = service_windows(value) {
        return Ok(windows);
    }
    let limits = value.get("rate_limits").unwrap_or(value);
    let mut windows = Vec::new();
    for (name, minutes) in [("five_hour", 300_i64), ("seven_day", 10080)] {
        if let Some(item) = limits.get(name) {
            if let Some(window) = limit_window(name, item, Some(minutes)) {
                windows.push(window);
            }
        }
    }
    if windows.is_empty() {
        bail!("claude document has no windows");
    }
    Ok(windows)
}

pub fn codex_windows(value: &Value) -> Result<Vec<Window>> {
    if let Some(windows) = service_windows(value) {
        return Ok(windows);
    }
    if let Some(limits) = value.get("rate_limits") {
        if let Some(windows) = snapshot(limits) {
            return Ok(windows);
        }
    }
    snapshot(value).context("codex document has no rate limits")
}

pub fn cursor_windows(value: &Value) -> Result<Vec<Window>> {
    if let Some(windows) = service_windows(value) {
        return Ok(windows);
    }
    let used_pct = value
        .pointer("/planUsage/totalPercentUsed")
        .and_then(as_f64)
        .context("cursor usage missing planUsage.totalPercentUsed")?;
    Ok(vec![Window {
        name: "billing_cycle".into(),
        used_pct,
        resets_at: value.get("billingCycleEnd").and_then(as_unix),
        window_minutes: None,
    }])
}

pub fn snapshot(value: &Value) -> Option<Vec<Window>> {
    if let Some(items) = value.as_array() {
        let item = items.iter().find(|item| {
            item.get("limit_id").and_then(Value::as_str) == Some("codex")
                || item.get("primary").is_some()
                || item.get("secondary").is_some()
        })?;
        return snapshot(item);
    }
    let mut windows = Vec::new();
    for name in ["primary", "secondary"] {
        if let Some(item) = value.get(name) {
            if let Some(window) = limit_window(name, item, None) {
                windows.push(window);
            }
        }
    }
    if windows.is_empty() {
        None
    } else {
        Some(windows)
    }
}

fn limit_window(name: &str, item: &Value, default_minutes: Option<i64>) -> Option<Window> {
    let (key, used_pct) = ["used_pct", "used_percentage", "used_percent", "utilization"]
        .iter()
        .find_map(|key| item.get(*key).and_then(as_f64).map(|value| (*key, value)))?;
    Some(Window {
        name: name.to_string(),
        used_pct: if key == "utilization" {
            percent_utilization(used_pct)
        } else {
            used_pct
        },
        resets_at: item.get("resets_at").and_then(as_unix),
        window_minutes: item
            .get("window_minutes")
            .and_then(Value::as_i64)
            .or(default_minutes),
    })
}

/// `utilization` from the Claude usage endpoint is a 0–1 fraction. Values above 1 are already percents.
fn percent_utilization(value: f64) -> f64 {
    if (0.0..=1.0).contains(&value) {
        value * 100.0
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utilization_fraction_becomes_a_percent() {
        let value = serde_json::json!({"five_hour": {"utilization": 0.82, "resets_at": 2}});
        let windows = claude_windows(&value).unwrap();
        assert_eq!(windows[0].used_pct, 82.0);
    }

    #[test]
    fn utilization_above_one_stays_a_percent() {
        let value = serde_json::json!({"five_hour": {"utilization": 82.0, "resets_at": 2}});
        let windows = claude_windows(&value).unwrap();
        assert_eq!(windows[0].used_pct, 82.0);
    }

    #[test]
    fn used_percentage_of_one_stays_one() {
        let value = serde_json::json!({"rate_limits": {"five_hour": {"used_percentage": 1, "resets_at": 2}}});
        let windows = claude_windows(&value).unwrap();
        assert_eq!(windows[0].used_pct, 1.0);
    }
}
