use std::collections::HashMap;

use anyhow::Result;
use clap::ValueEnum;
use rusqlite::OptionalExtension;

use crate::knowledge::query::KnowledgeSearchResult;
use crate::knowledge::KnowledgeStore;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum SortOrder {
    #[default]
    Relevance,
    Date,
}

impl SortOrder {
    pub(crate) fn parse(value: Option<&str>) -> Result<Self> {
        match value.unwrap_or("relevance") {
            "relevance" => Ok(Self::Relevance),
            "date" => Ok(Self::Date),
            other => anyhow::bail!("unknown search sort order {other}; expected relevance or date"),
        }
    }
}

pub(crate) fn indexed_dates(
    store: &KnowledgeStore,
    results: &[KnowledgeSearchResult],
) -> Result<HashMap<i64, Option<i64>>> {
    let mut dates = HashMap::new();
    let mut statement = store
        .conn()
        .prepare("SELECT mtime_ns FROM knowledge_files WHERE id = ?1")?;
    for result in results {
        if dates.contains_key(&result.file_id) {
            continue;
        }
        let date = statement
            .query_row([result.file_id], |row| row.get::<_, Option<i64>>(0))
            .optional()?
            .flatten();
        dates.insert(result.file_id, date);
    }
    Ok(dates)
}

pub(crate) fn date_label(mtime_ns: i64) -> Option<String> {
    let seconds = mtime_ns.div_euclid(1_000_000_000);
    let nanos = mtime_ns.rem_euclid(1_000_000_000) as u32;
    chrono::DateTime::from_timestamp(seconds, nanos).map(|time| time.format("%Y-%m-%d").to_string())
}

pub(crate) fn sort_recent(
    results: &mut [KnowledgeSearchResult],
    dates: &HashMap<i64, Option<i64>>,
) {
    results.sort_by(|left, right| {
        dates
            .get(&right.file_id)
            .copied()
            .flatten()
            .cmp(&dates.get(&left.file_id).copied().flatten())
            .then_with(|| {
                right
                    .score
                    .partial_cmp(&left.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
}
