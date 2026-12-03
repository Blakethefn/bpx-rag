use std::fs;
use std::path::Path;

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::usagewatch::board::{self, Service};
use crate::usagewatch::parse;
use crate::usagewatch::paths;

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

pub fn fetch(previous: Option<&Service>, now: DateTime<Utc>, stale_secs: u64) -> Result<Service> {
    if let Some(path) = paths::env_path("USAGEWATCH_CLAUDE_FIXTURE") {
        return crate::usagewatch::fixture::service(&path, "claude", now);
    }
    match remote(previous, now, stale_secs) {
        Ok(service) => Ok(service),
        Err(error) => Ok(board::keep(previous, "claude", now, stale_secs, &error)),
    }
}

fn remote(
    previous: Option<&Service>,
    now: DateTime<Utc>,
    stale_secs: u64,
) -> Result<Service, String> {
    let path = paths::home().join(".claude/.credentials.json");
    let Some(token) = oauth_token(&path)? else {
        return Ok(board::remembered(
            previous,
            "claude",
            now,
            stale_secs,
            "claude credentials missing",
        ));
    };
    // The usage endpoint is unofficial. A 429 is returned once and not retried.
    let body = usage_body(&token)?;
    let value: Value = serde_json::from_str(&body)
        .map_err(|_| "claude usage response was not json".to_string())?;
    let windows = parse::claude_windows(&value).map_err(|error| error.to_string())?;
    Ok(board::live("claude", windows, now))
}

fn oauth_token(path: &Path) -> Result<Option<String>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)
        .map_err(|_| "claude credentials file is unreadable".to_string())?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| "claude credentials file is invalid".to_string())?;
    let token = value
        .pointer("/claudeAiOauth/accessToken")
        .or_else(|| value.get("accessToken"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    Ok(token)
}

fn usage_body(token: &str) -> Result<String, String> {
    let response = crate::usagewatch::http::agent()
        .get(USAGE_URL)
        .header("Authorization", &format!("Bearer {token}"))
        .header("anthropic-version", "2023-06-01")
        .call();
    match response {
        Ok(mut response) => response
            .body_mut()
            .read_to_string()
            .map_err(|_| "claude usage response was not text".to_string()),
        Err(ureq::Error::StatusCode(code)) => Err(format!("claude usage http {code}")),
        Err(_) => Err("claude usage request failed".into()),
    }
}
