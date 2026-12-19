//! Contrato do log do SRBMiner com o log público e autorizado do autor
//! (`portable-data/`, SRBMiner 3.8.0, RTX 3070 física) — espelha `test_miner_log.py`.

use std::path::PathBuf;

use hashpilot_core::miner_log::{AVERAGE, RATE, STAMP, StampZone, log_timestamp, parse_gpu_log};
use hashpilot_core::text::splitlines;

fn real_log() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../portable-data/miner-logs/maximum-20261024-200354.log");
    std::fs::read_to_string(path).expect("log real de portable-data")
}

#[test]
fn last_sample_of_the_real_380_log() {
    let text = real_log();
    let last = splitlines(&text).last().copied().unwrap();
    let now = log_timestamp(last, StampZone::UTC).unwrap() + 1.0;
    let (state, future) = parse_gpu_log(&text, Some("GPU-fixture"), 0, now, true, StampZone::UTC);
    assert_eq!(state.version.as_deref(), Some("3.8.0"));
    assert_eq!(state.connection, "Conectado à pool");
    assert_eq!(state.hashrate, Some(76.08));
    assert_eq!((state.accepted, state.rejected, state.hw_errors), (8, 0, 0));
    assert_eq!(state.average_1m, Some(76.22));
    assert_eq!(state.average_15m, Some(74.10));
    assert!(state.rate_points.len() > 5);
    assert_eq!(future, None);
}

#[test]
fn every_rate_line_matches_except_total() {
    let text = real_log();
    let lines = splitlines(&text);
    let rates: Vec<&&str> = lines
        .iter()
        .filter(|line| line.contains(" TH/s [") && !line.contains("Total:"))
        .collect();
    assert!(!rates.is_empty());
    for line in rates {
        assert!(STAMP.is_match(line), "{line}");
        assert!(RATE.is_match(line), "{line}");
    }
    assert!(
        lines
            .iter()
            .filter(|line| line.contains("] Total:"))
            .all(|line| !RATE.is_match(line))
    );
    assert!(lines.iter().any(|line| AVERAGE.is_match(line)));
}

/// Trechos reais do log da RTX 3070 em 05/12/2026 (SRBMiner 3.9.3): a Quantus vem em MH/s e
/// a linha é marcada com o algoritmo, que continua visível só pelo cabeçalho `[A0][...]`.
#[test]
fn algoritmo_marca_a_moeda_da_linha() {
    use hashpilot_core::miner_log::{StampZone, parse_gpu_log, pearl_hashrate};
    let quantus = "[2026-12-05 20:20:04] Uptime: 0d 00:22:01\n\
                   [2026-12-05 20:20:04] [A0][quantus]\n\
                   [2026-12-05 20:20:04] GPU0 RTX 3070: 339.86 MH/s [T:75C FAN:92% P:163.5W EFF:2.079 CC:1620 VDDC:838 MC:5001 A:26 R:0 HW:0]\n";
    let now = 1_800_000_000.0;
    let (state, _) = parse_gpu_log(quantus, Some("GPU-x"), 0, now, true, StampZone::UTC);
    assert_eq!(state.algorithm.as_deref(), Some("quantus"));
    let value = serde_json::to_value(&state).unwrap();
    assert!(pearl_hashrate(&value).is_none());
    let pearl = "[2026-12-05 19:14:21] Algorithm/s: pearlhash [2.00% fee]\n\
                 [2026-12-05 19:14:52] GPU0 RTX 3070: 76.08 TH/s [T:73C FAN:83% P:151.6W EFF:0.502 CC:1650 VDDC:850 MC:5001 A:0 R:0 HW:0]\n\
                 [2026-12-05 21:00:00] Miner version: 3.9.5\n";
    let (state, _) = parse_gpu_log(pearl, Some("GPU-x"), 0, now, true, StampZone::UTC);
    // Processo novo no mesmo log: o algoritmo antigo não vale mais.
    assert_eq!(state.algorithm, None);
    assert!(
        serde_json::to_value(&state)
            .unwrap()
            .get("algorithm")
            .is_none()
    );
    assert_eq!(
        pearl_hashrate(&serde_json::json!({"hashrate": 78.5})),
        Some(&serde_json::json!(78.5))
    );
    assert!(pearl_hashrate(&serde_json::json!({"hashrate": 0.00033577})).is_none());
}
