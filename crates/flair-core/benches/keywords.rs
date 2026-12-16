//! Cost of a keystroke observed for the keyword expansion (goal: < 20 µs).
#![allow(clippy::expect_used)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use flair_core::settings::config::ExpansionMode;
use flair_core::snippets::keywords::{Matcher, Rules};

fn keystroke(c: &mut Criterion) {
    for count in [10, 1000] {
        let mut matcher = Matcher::new(Rules {
            keywords: (0..count)
                .map(|i| (format!(";mot{i}e"), i.to_string()))
                .collect(),
            mode: ExpansionMode::Immediate,
            within_words: false,
        });
        c.bench_function(&format!("keystroke_{count}_keywords"), |b| {
            b.iter(|| matcher.push(black_box('e')).is_some())
        });
    }
}

criterion_group!(benches, keystroke);
criterion_main!(benches);
