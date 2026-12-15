//! Offline fidelity harness for the 7 golden-era factory presets.
//! Run: `cargo run --release -p rb-daw --example fidelity_harness`

use rb_daw::fidelity::{dbfs, run_fidelity_harness};

fn main() {
    let reports = run_fidelity_harness();
    println!(
        "{:<32} {:>10} {:>10} {:>9} {:>10} {:>8}",
        "PRESET", "PEAK dBFS", "TP dBFS", "DC dBFS", "LIM GR dB", "STATUS"
    );
    let mut ok = true;
    for r in &reports {
        let pass = r.passes();
        ok &= pass;
        println!(
            "{:<32} {:>10.2} {:>10.2} {:>9.1} {:>10.4} {:>8}",
            r.preset,
            dbfs(r.peak),
            r.true_peak_dbfs,
            r.dc_dbfs,
            r.limiter_gr_db,
            if pass { "PASS" } else { "FAIL" }
        );
    }
    if !ok {
        eprintln!("fidelity harness FAILED");
        std::process::exit(1);
    }
    println!("All {} presets passed.", reports.len());
}
