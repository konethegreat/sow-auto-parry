use sow_auto_parry::core::scanner::{AobPattern, scan_slice};
use sow_auto_parry::signatures::SIGNATURE_CATALOG;
use std::env;
use std::fs;
use std::process;

fn main() {
    let Some(path) = env::args().nth(1) else {
        eprintln!("Usage: aob-verify <path-to-ShadowOfWar.exe>");
        process::exit(2);
    };
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("Failed to read {path}: {err}");
            process::exit(1);
        }
    };

    println!(
        "Scanning {path} ({:.2} MiB) against {} signatures...\n",
        bytes.len() as f64 / (1024.0 * 1024.0),
        SIGNATURE_CATALOG.len()
    );

    let mut ok = 0usize;
    let mut bad = 0usize;
    for spec in SIGNATURE_CATALOG {
        let pat = match AobPattern::parse(spec.pattern) {
            Ok(p) => p,
            Err(err) => {
                println!("[INVALID] {:<26} -> {err}", spec.id);
                bad += 1;
                continue;
            }
        };
        let hits = scan_slice(&bytes, &pat);
        if hits.len() == 1 {
            let off = hits[0];
            println!(
                "[OK]      {:<26} -> file offset 0x{:08X} (patch +0x{:X} = 0x{:08X})",
                spec.id,
                off,
                spec.patch_offset,
                off + spec.patch_offset
            );
            ok += 1;
        } else {
            println!("[FAIL]    {:<26} -> {} matches", spec.id, hits.len());
            bad += 1;
        }
    }

    println!("\nSummary: {ok} unique, {bad} missing/ambiguous.");
    if bad > 0 {
        process::exit(1);
    }
}
