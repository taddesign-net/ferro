//! Size baseline: the same std surface as `ezpz-eval` without the solver.
fn main() {
    let start = std::time::Instant::now();
    let v: Vec<f64> = std::env::args()
        .skip(1)
        .filter_map(|s| s.parse().ok())
        .collect();
    println!(
        "{} {:?} {}",
        v.iter().sum::<f64>(),
        std::panic::catch_unwind(|| 1).ok(),
        start.elapsed().as_secs_f64()
    );
}
