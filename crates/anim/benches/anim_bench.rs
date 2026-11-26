//! Criterion benchmarks for `deskr-anim` sub-stepped springs and easings.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use deskr_anim::{Easing, SpringParams, SpringState, TweenState};

fn bench_anim_steppers(c: &mut Criterion) {
    let params = SpringParams {
        stiffness: 240.0,
        damping: 26.0,
    };
    c.bench_function("spring_step_clamped_144hz", |b| {
        let mut s = SpringState::settled(0.0);
        s.retarget(240.0);
        b.iter(|| {
            if s.is_settled(0.01) {
                s.retarget(if s.target > 100.0 { 0.0 } else { 240.0 });
            }
            black_box(s.step_clamped(black_box(params), black_box(1.0 / 144.0)))
        });
    });

    c.bench_function("tween_step_144hz", |b| {
        let mut t = TweenState::settled(0.0);
        t.start_or_retarget(1.0, 0.18, Easing::EaseOutCubic);
        b.iter(|| {
            if t.is_settled() {
                t.start_or_retarget(
                    if t.value() > 0.5 { 0.0 } else { 1.0 },
                    0.18,
                    Easing::EaseOutCubic,
                );
            }
            black_box(t.step(black_box(1.0 / 144.0)))
        });
    });
}

criterion_group!(benches, bench_anim_steppers);
criterion_main!(benches);
