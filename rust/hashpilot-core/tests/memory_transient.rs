//! Leitura transitória do clock de memória não pode tirar um candidato da lista.
//!
//! Caso real (06/12/2026 22:30:13, RTX 3070): com 810 MHz travado, uma única leitura de 2 s
//! em 5001 (troca P5→P3) marcou 810 como inalcançável. O controlador seguiu 4 dias só entre
//! 6801 e 5001 e ficou em 5001 (~10 W a mais, ~1,2 TH/s a menos) até reiniciar em 11/12.

use hashpilot_core::thermal_target::{MEMORY_REEXPLORE_S, MemoryExplorer};

fn explorer_em_810() -> (MemoryExplorer, f64) {
    let mut explorer = MemoryExplorer::new(&[7001.0, 6801.0, 5001.0, 810.0, 405.0], 76.0);
    explorer.best_mhz = Some(810.0);
    explorer.explored_at = 1000.0;
    explorer.reexplore_backoff = true;
    assert_eq!(
        explorer.step(2000.0, Some(75.0), Some(78.0), Some(0.0), None, None),
        Some(810.0)
    );
    let mut now = 2000.0;
    for _ in 0..30 {
        now += 2.0;
        explorer.step(
            now,
            Some(75.0),
            Some(78.0),
            Some(0.0),
            Some(810.0),
            Some(152.0),
        );
    }
    (explorer, now)
}

#[test]
fn uma_leitura_de_2_s_em_5001_nao_tira_o_810() {
    let (mut explorer, mut now) = explorer_em_810();
    now += 2.0;
    assert_eq!(
        explorer.step(
            now,
            Some(75.0),
            Some(78.0),
            Some(0.0),
            Some(5001.0),
            Some(148.0)
        ),
        None
    );
    for _ in 0..30 {
        now += 2.0;
        assert_eq!(
            explorer.step(
                now,
                Some(75.0),
                Some(78.0),
                Some(0.0),
                Some(810.0),
                Some(152.0)
            ),
            None
        );
    }
    assert!(explorer.unreachable.is_empty());
    assert_eq!(
        (explorer.best_mhz, explorer.current_mhz),
        (Some(810.0), Some(810.0))
    );
    // Na reexploração 810 é o primeiro medido e os demais seguem na fila.
    explorer.step(
        1000.0 + MEMORY_REEXPLORE_S + 1.0,
        Some(75.0),
        Some(78.0),
        Some(0.0),
        Some(810.0),
        Some(152.0),
    );
    assert_eq!(explorer.current_mhz, Some(810.0));
    assert_eq!(explorer.queue, vec![7001.0, 6801.0, 5001.0, 405.0]);
}

#[test]
fn diferenca_que_dura_20_s_ainda_pula_o_candidato() {
    // Série 30 em CUDA: pedir 7001 deixa a memória em 6801 (diferença permanente).
    let mut explorer = MemoryExplorer::new(&[7001.0, 6801.0, 5001.0], 78.0);
    assert_eq!(
        explorer.step(0.0, Some(75.0), Some(80.0), Some(0.0), Some(6801.0), None),
        Some(7001.0)
    );
    assert_eq!(
        explorer.step(12.0, Some(75.0), Some(80.0), Some(0.0), Some(6801.0), None),
        None
    );
    assert_eq!(
        explorer.step(32.0, Some(75.0), Some(80.0), Some(0.0), Some(6801.0), None),
        Some(6801.0)
    );
    assert!(explorer.unreachable.contains(&7001.0f64.to_bits()));
    assert!(!explorer.reached.contains(&7001.0f64.to_bits()));
}

#[test]
fn clock_ja_aplicado_que_caiu_por_ociosidade_volta_na_rodada_seguinte() {
    // Pool fora por 30 s: a placa cai para 405 com 810 travado. Sai desta rodada, volta na próxima.
    let (mut explorer, mut now) = explorer_em_810();
    for _ in 0..15 {
        now += 2.0;
        explorer.step(now, Some(70.0), None, Some(0.0), Some(405.0), Some(40.0));
    }
    let bits = 810.0f64.to_bits();
    assert!(explorer.unreachable.contains(&bits));
    assert_ne!(explorer.current_mhz, Some(810.0));
    assert!(!explorer.queue.contains(&810.0));
    // Driver simulado: 7001 roda a 6801; 405 aplica, mas rende menos.
    let read = |current: Option<f64>| current.map(|clock| clock.min(6801.0));
    let rate = |current: Option<f64>| if current == Some(405.0) { 60.0 } else { 78.0 };
    for _ in 0..3000 {
        now += 2.0;
        let current = explorer.current_mhz;
        let watts = if current.unwrap_or(0.0) > 1000.0 {
            168.0
        } else {
            152.0
        };
        explorer.step(
            now,
            Some(75.0),
            Some(rate(current)),
            Some(0.0),
            read(current),
            Some(watts),
        );
    }
    assert!(explorer.queue.is_empty());
    assert!(explorer.best_mhz.is_some_and(|best| best > 1000.0));
    let later = explorer.explored_at + explorer.reexplore_after_s;
    let current = explorer.current_mhz;
    explorer.step(
        later,
        Some(75.0),
        Some(78.0),
        Some(0.0),
        read(current),
        Some(168.0),
    );
    assert!(!explorer.unreachable.contains(&bits));
    assert!(explorer.queue.contains(&810.0));
    // 7001 nunca foi visto aplicado: fica de fora.
    assert!(explorer.unreachable.contains(&7001.0f64.to_bits()));
    assert!(!explorer.queue.contains(&7001.0));
}
