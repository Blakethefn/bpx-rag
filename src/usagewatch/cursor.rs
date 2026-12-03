use std::path::Path;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;

use crate::usagewatch::board::{self, Service};
use crate::usagewatch::parse;
use crate::usagewatch::paths;

const TOKEN_KEY: &str = "cursorAuth/accessToken";
const USAGE_URL: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";

pub fn fetch(previous: Option<&Service>, now: DateTime<Utc>, stale_secs: u64) -> Result<Service> {
    if let Some(path) = paths::env_path("USAGEWATCH_CURSOR_FIXTURE") {
        return crate::usagewatch::fixture::service(&path, "cursor", now);
    }
    let path = paths::home().join(".config/Cursor/User/globalStorage/state.vscdb");
    if !path.is_file() {
        return Ok(board::unavailable("cursor"));
    }
    let token = match read_token(&path) {
        Ok(Some(token)) => token,
        Ok(None) => return Ok(board::unavailable("cursor")),
        Err(error) => {
            return Ok(board::keep(
                previous,
                "cursor",
                now,
                stale_secs,
                &error.to_string(),
            ))
        }
    };
    match period_body(&token) {
        Ok(body) => match parse_period(&body) {
            Ok(windows) => Ok(board::live("cursor", windows, now)),
            Err(error) => Ok(board::keep(
                previous,
                "cursor",
                now,
                stale_secs,
                &error.to_string(),
            )),
        },
        Err(error) => Ok(board::keep(previous, "cursor", now, stale_secs, &error)),
    }
}

fn read_token(path: &Path) -> Result<Option<String>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("failed to open {}", path.display()))?;
    let mut stmt = conn
        .prepare("SELECT value FROM ItemTable WHERE key = ?1")
        .context("failed to query Cursor state")?;
    let mut rows = stmt.query(params![TOKEN_KEY])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let raw = match row.get_ref(0)? {
        rusqlite::types::ValueRef::Text(bytes) | rusqlite::types::ValueRef::Blob(bytes) => {
            String::from_utf8_lossy(bytes).into_owned()
        }
        rusqlite::types::ValueRef::Null => return Ok(None),
        _ => bail!("cursor token column is not text"),
    };
    let token = normalize_token(&raw);
    if token.is_empty() {
        Ok(None)
    } else {
        Ok(Some(token))
    }
}

fn normalize_token(raw: &str) -> String {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix('"').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('"').unwrap_or(trimmed);
    trimmed.trim().to_string()
}

fn period_body(token: &str) -> Result<String, String> {
    let response = crate::usagewatch::http::agent()
        .post(USAGE_URL)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .header("Connect-Protocol-Version", "1")
        .send("{}");
    match response {
        Ok(mut response) => response
            .body_mut()
            .read_to_string()
            .map_err(|_| "cursor usage response was not text".to_string()),
        Err(ureq::Error::StatusCode(code)) => Err(format!("cursor usage http {code}")),
        Err(_) => Err("cursor usage request failed".into()),
    }
}

fn parse_period(body: &str) -> Result<Vec<crate::usagewatch::board::Window>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "cursor usage response was not json".to_string())?;
    parse::cursor_windows(&value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_token_with_bound_key() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("state.vscdb");
        let conn = Connection::open(&db).unwrap();
        conn.execute("CREATE TABLE ItemTable (key TEXT, value TEXT)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO ItemTable (key, value) VALUES (?1, ?2)",
            params!["other", "not-the-token"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ItemTable (key, value) VALUES (?1, ?2)",
            params![TOKEN_KEY, "\"fixture-token\""],
        )
        .unwrap();
        drop(conn);
        let token = read_token(&db).unwrap().unwrap();
        assert_eq!(token, "fixture-token");
    }
}
