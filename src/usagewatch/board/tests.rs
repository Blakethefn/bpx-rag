use super::*;
use chrono::{Duration, Utc};

#[test]
fn rank_orders_known_services_before_unknown() {
    assert_eq!(rank("claude"), 0);
    assert_eq!(rank("codex"), 1);
    assert_eq!(rank("cursor"), 2);
    assert_eq!(rank("zed"), 3);
    assert_eq!(rank(""), 3);
    assert!(rank("claude") < rank("codex"));
    assert!(rank("codex") < rank("cursor"));
    assert!(rank("cursor") < rank("zed"));
}

#[test]
fn failure_keeps_cached_then_stale() {
    let now = Utc::now();
    let previous = live("claude", vec![window(12.0)], now);
    let cached = keep(Some(&previous), "claude", now, 900, "claude usage http 429");
    assert_eq!(cached.status, Status::Cached);
    assert_eq!(cached.windows[0].used_pct, 12.0);
    assert!(cached.error.unwrap().contains("429"));

    let old = now - Duration::seconds(901);
    let previous = live("claude", vec![window(12.0)], old);
    let stale = keep(Some(&previous), "claude", now, 900, "claude usage http 429");
    assert_eq!(stale.status, Status::Stale);

    let missing = keep(None, "claude", now, 900, "claude credentials missing");
    assert_eq!(missing.status, Status::Unavailable);
}

fn window(used_pct: f64) -> Window {
    Window {
        name: "five_hour".into(),
        used_pct,
        resets_at: Some(2),
        window_minutes: Some(300),
    }
}
