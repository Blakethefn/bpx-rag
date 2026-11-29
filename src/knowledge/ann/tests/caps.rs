use std::time::Instant;

use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

const DIMENSIONS: usize = 768;
const COUNT: usize = 41_005;
const CLUSTERS: u64 = 256;
const NOISE: f32 = 0.6;
const CAPS: [usize; 7] = [64, 128, 256, 512, 1_024, 2_048, 8_192];
const QUERIES: usize = 32;
const TOP_K: usize = 10;

fn mix(state: u64) -> u64 {
    state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407)
}

fn fill_centered(out: &mut [f32], mut state: u64) {
    for value in out.iter_mut() {
        state = mix(state);
        *value = ((state >> 40) as f32 / ((1_u32 << 24) as f32)) - 0.5;
    }
}

fn normalize(out: &mut [f32]) {
    let norm = out.iter().map(|value| value * value).sum::<f32>().sqrt();
    out.iter_mut().for_each(|value| *value /= norm);
}

fn write_vector(out: &mut [f32], index: u64, uniform: bool) {
    if uniform {
        fill_centered(out, mix(index.wrapping_add(0x9E37_79B9_7F4A_7C15)));
        normalize(out);
        return;
    }
    let mut center = [0f32; DIMENSIONS];
    let mut noise = [0f32; DIMENSIONS];
    fill_centered(&mut center, mix(index % CLUSTERS));
    fill_centered(&mut noise, mix(index.wrapping_add(0x9E37_79B9_7F4A_7C15)));
    for (slot, (base, jitter)) in out.iter_mut().zip(center.into_iter().zip(noise)) {
        *slot = base + NOISE * jitter;
    }
    normalize(out);
}

fn production_index(uniform: bool) -> Index {
    let options = IndexOptions {
        dimensions: DIMENSIONS,
        metric: MetricKind::Cos,
        quantization: ScalarKind::F32,
        connectivity: 16,
        expansion_add: 128,
        expansion_search: 1_024,
        multi: false,
    };
    let index = Index::new(&options).expect("hnsw index");
    index.reserve(COUNT).expect("reserve");
    let mut vector = vec![0f32; DIMENSIONS];
    for row in 0..COUNT {
        write_vector(&mut vector, row as u64, uniform);
        index.add(row as u64 + 1, &vector).expect("add vector");
    }
    index
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(|left, right| left.total_cmp(right));
    samples[samples.len() / 2]
}

fn sweep(uniform: bool) {
    let label = if uniform { "uniform" } else { "clustered" };
    let started = Instant::now();
    let index = production_index(uniform);
    let build_ms = started.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(index.size(), COUNT);
    assert_eq!(index.expansion_search(), 1_024);

    let mut scratch = vec![0f32; DIMENSIONS];
    let mut queries = Vec::with_capacity(QUERIES);
    let mut exact = Vec::with_capacity(QUERIES);
    for query_id in 0..QUERIES {
        write_vector(&mut scratch, 1_000_000 + query_id as u64 * 997, uniform);
        let truth = index.exact_search(&scratch, TOP_K).expect("exact search");
        assert_eq!(truth.keys.len(), TOP_K);
        exact.push(truth.keys);
        queries.push(scratch.clone());
    }

    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!(
        "synthetic hnsw profile={profile} distribution={label} count={COUNT} dim={DIMENSIONS} \
         clusters={CLUSTERS} noise={NOISE} connectivity=16 expansion_add=128 \
         expansion_search={} build_ms={build_ms:.1}",
        index.expansion_search()
    );

    let mut recall_at = [0usize; CAPS.len()];
    for (slot, cap) in CAPS.into_iter().enumerate() {
        for query in &queries {
            index.search(query, cap).expect("warmup");
        }
        let mut samples = Vec::with_capacity(QUERIES);
        let mut hits = 0usize;
        let mut returned = 0usize;
        for (query, truth) in queries.iter().zip(exact.iter()) {
            let started = Instant::now();
            let matches = index.search(query, cap).expect("ann search");
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
            returned += matches.keys.len();
            hits += truth
                .iter()
                .filter(|key| matches.keys.contains(key))
                .count();
        }
        assert_eq!(returned, cap * QUERIES);
        recall_at[slot] = hits;
        let total = QUERIES * TOP_K;
        println!(
            "distribution={label} cap={cap} median_ms={:.3} recall_at_10={:.4} hits={hits} missed={} returned={}",
            median(&mut samples),
            hits as f64 / total as f64,
            total - hits,
            returned / QUERIES
        );
    }
    let expected = if uniform {
        [219, 219, 219, 219, 219, 284, 320]
    } else {
        [320; 7]
    };
    assert_eq!(recall_at, expected, "{label} Recall@10 hits");
}

#[test]
#[ignore = "builds two 41005-vector indexes; prints cap latency and Recall@10"]
fn candidate_cap_recall_against_exact_neighbors() {
    sweep(false);
    sweep(true);
}
