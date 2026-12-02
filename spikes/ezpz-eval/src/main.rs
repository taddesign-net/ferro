//! Native runner: `ezpz-eval [reps]` prints every case; `ezpz-eval compare a.txt b.txt`
//! prints the largest difference per case between two reports.

use std::collections::BTreeMap;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("compare") {
        if let (Some(a), Some(b)) = (args.get(2), args.get(3)) {
            compare(a, b);
        } else {
            eprintln!("usage: ezpz-eval compare <a.txt> <b.txt>");
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("fuzz") {
        let n: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20_000);
        std::panic::set_hook(Box::new(|_| {}));
        for wild in [false, true] {
            let (mut c, mut panics, mut first) = ([0u64; 3], 0u64, None);
            for seed in 0..n {
                match std::panic::catch_unwind(|| ezpz_eval::fuzz_one(seed, wild)) {
                    Ok("satisfied") => c[0] += 1,
                    Ok("unsatisfied") => c[1] += 1,
                    Ok(_) => c[2] += 1,
                    Err(e) => {
                        panics += 1;
                        if first.is_none() {
                            let msg = e
                                .downcast_ref::<String>()
                                .cloned()
                                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
                            first = Some((seed, msg.unwrap_or_default()));
                        }
                    }
                }
            }
            println!("FUZZ wild_ids={wild} n={n}: satisfied {} unsatisfied {} error {} panics {panics} first {:?}", c[0], c[1], c[2], first);
        }
        return;
    }
    let reps: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
    std::panic::set_hook(Box::new(|info| eprintln!("panic: {info}")));
    let start = Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    println!(
        "TARGET {}-{} (native)",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    for i in 0..ezpz_eval::case_count() {
        match std::panic::catch_unwind(|| ezpz_eval::run_case(i, &now, reps)) {
            Ok(s) => print!("{s}"),
            Err(_) => println!("CASE #{i} PANICKED"),
        }
    }
}

/// label -> id -> value
type Values = BTreeMap<String, BTreeMap<usize, f64>>;

fn read(path: &str) -> Values {
    let mut out = Values::new();
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut case = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("CASE ") {
            case = rest.split(' ').next().unwrap_or("").to_string();
        } else if let Some(rest) = line.strip_prefix("V ") {
            // V <label words...> <id> <bits> <value>
            let parts: Vec<&str> = rest.split(' ').collect();
            if parts.len() >= 3 {
                let n = parts.len();
                let label = format!("{case}/{}", parts[..n - 3].join(" "));
                let id: usize = parts[n - 3].parse().unwrap_or(usize::MAX);
                let bits = u64::from_str_radix(parts[n - 2], 16).unwrap_or(0);
                out.entry(label)
                    .or_default()
                    .insert(id, f64::from_bits(bits));
            }
        }
    }
    out
}

fn compare(a: &str, b: &str) {
    let (va, vb) = (read(a), read(b));
    println!(
        "{:<45} {:>8} {:>14} {:>10}",
        "case/solve", "values", "max |diff| mm", "bit-equal"
    );
    for (label, ma) in &va {
        let Some(mb) = vb.get(label) else {
            println!("{label:<45} missing in {b}");
            continue;
        };
        let mut max = 0.0f64;
        let mut equal = ma.len() == mb.len();
        for (id, x) in ma {
            match mb.get(id) {
                Some(y) => {
                    max = max.max((x - y).abs());
                    equal &= x.to_bits() == y.to_bits();
                }
                None => equal = false,
            }
        }
        println!("{label:<45} {:>8} {:>14.3e} {:>10}", ma.len(), max, equal);
    }
}
