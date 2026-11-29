// Release scaling crossed from exact-faster at 10k to ANN-faster at 16,384 vectors.
pub(super) const RETRIEVAL_ANN_THRESHOLD: i64 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IndexScope<'a> {
    Exact,
    Source(&'a str),
    Global,
}

pub(super) fn index_scope<'a>(
    source_label: Option<&'a str>,
    scoped_embedding_count: i64,
) -> IndexScope<'a> {
    if scoped_embedding_count < RETRIEVAL_ANN_THRESHOLD {
        IndexScope::Exact
    } else if let Some(source_label) = source_label {
        IndexScope::Source(source_label)
    } else {
        IndexScope::Global
    }
}
