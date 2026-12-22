use std::env;
use std::io;
use std::path::Path;
use std::time::Instant;

use pintura_cli::CheckRunner;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let iterations: usize = args
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let decks = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        vec![
            "presentations/example".into(),
            "presentations/board-update".into(),
            "presentations/default-theme".into(),
            "presentations/balance-sheet".into(),
            "src/Pintura.Tests/fixtures/charts".into(),
            "src/Pintura.Tests/fixtures/faults".into(),
        ]
    };

    for deck in decks {
        let path = Path::new(&deck);
        let mut sink = io::sink();
        let cold_start = Instant::now();
        let _ = CheckRunner::run(path, false, None, true, &mut sink);
        let cold_ms = cold_start.elapsed().as_secs_f64() * 1000.0;

        let warm_start = Instant::now();
        for _ in 0..iterations {
            let _ = CheckRunner::run(path, false, None, true, &mut sink);
        }
        let warm_ms = (warm_start.elapsed().as_secs_f64() * 1000.0) / iterations as f64;
        println!("{deck}: cold={cold_ms:.2}ms warm_avg({iterations})={warm_ms:.2}ms");
    }
}
