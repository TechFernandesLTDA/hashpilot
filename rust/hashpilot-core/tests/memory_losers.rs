//! Perdedor seguido é suspenso por rodadas crescentes; teste quente sai em segundos.
//!
//! Números da RTX 3070 em 05-12/12/2026 (simulação, não medição nova): 810 MHz ~78,5 TH/s
//! a 153 W; 6801 MHz ~77,4 TH/s a 171-176 W, passando de 77 °C nos primeiros minutos.

use hashpilot_core::thermal_target::MemoryExplorer;

const HOUR: f64 = 3600.0;

fn key(clock: f64) -> u64 {
    clock.to_bits()
}

/// Passos de `step` s por `hours` h; devolve (segundos, clock) de cada troca pedida.
fn run(
    explorer: &mut MemoryExplorer,
    hours: f64,
    step: f64,
    rate: &dyn Fn(f64) -> f64,
    temp: &dyn Fn(f64, f64) -> f64,
) -> Vec<(f64, f64)> {
    let mut changes = Vec::new();
    let mut now = 0.0;
    while now < hours * HOUR {
        let current = explorer.current_mhz.unwrap_or(810.0);
        let since = now - explorer.applied_at;
        let watts = if current > 1000.0 { 176.0 } else { 153.0 };
        if let Some(out) = explorer.step(
            now,
            Some(temp(current, since)),
            Some(rate(current)),
            Some(0.0),
            Some(current),
            Some(watts),
        ) {
            changes.push((now, out));
        }
        now += step;
    }
    changes
}

fn rate(clock: f64) -> f64 {
    if clock > 1000.0 { 77.4 } else { 78.5 }
}

fn cool(_: f64, _: f64) -> f64 {
    74.0
}

fn explorer() -> MemoryExplorer {
    let mut explorer = MemoryExplorer::new(&[6801.0, 810.0], 76.0);
    explorer.best_mhz = Some(810.0);
    explorer
}

#[test]
fn vencedor_zera_a_sequencia_de_derrotas() {
    let mut explorer = explorer();
    explorer.losses.insert(key(6801.0), 3);
    run(
        &mut explorer,
        0.5,
        10.0,
        &|clock| if clock > 1000.0 { 80.0 } else { 78.5 },
        &cool,
    );
    assert_eq!(explorer.best_mhz, Some(6801.0));
    assert!(!explorer.losses.contains_key(&key(6801.0)));
    assert_eq!(explorer.losses.get(&key(810.0)), Some(&1));
}

#[test]
fn medicao_velha_nunca_e_pulada() {
    let mut explorer = explorer();
    explorer.skip.insert(key(6801.0), 4);
    explorer.measured_at.insert(key(6801.0), -80.0 * HOUR);
    // Primeiro passo sem clock aplicado abre a rodada.
    explorer.step(0.0, Some(74.0), None, Some(0.0), None, None);
    assert_eq!(explorer.current_mhz, Some(810.0));
    assert_eq!(explorer.queue, vec![6801.0]);
    assert!(!explorer.skip.contains_key(&key(6801.0)));
}

#[test]
fn candidato_quente_sai_em_segundos() {
    // Como em 12/12/2026 13:12: 6801 passou de 77 °C aos 32 s e ficou acima por 84 leituras.
    let mut explorer = explorer();
    let temp = |clock: f64, since: f64| {
        if clock > 1000.0 && since >= 30.0 {
            77.5
        } else {
            74.0
        }
    };
    let changes = run(&mut explorer, 0.4, 2.0, &rate, &temp);
    let start = changes
        .iter()
        .find(|(_, clock)| *clock == 6801.0)
        .unwrap()
        .0;
    let back = changes
        .iter()
        .find(|(at, clock)| *clock == 810.0 && *at > start)
        .unwrap()
        .0;
    assert!(back - start < 60.0, "{start} -> {back}");
    assert_eq!(
        explorer
            .scores
            .iter()
            .find(|(clock, _)| *clock == 6801.0)
            .map(|(_, score)| *score),
        Some(0.0)
    );
    assert_eq!(explorer.best_mhz, Some(810.0));
}

#[test]
fn melhor_atual_quente_nao_e_interrompido() {
    // O melhor atual é a referência: calor nele fica com o controle do núcleo.
    let mut explorer = explorer();
    let temp = |clock: f64, since: f64| {
        if clock < 1000.0 && since < 60.0 {
            77.5
        } else {
            74.0
        }
    };
    let changes = run(&mut explorer, 0.4, 2.0, &rate, &temp);
    let order: Vec<f64> = changes.iter().map(|(_, clock)| *clock).take(2).collect();
    assert_eq!(order, vec![810.0, 6801.0]);
    assert!(
        explorer
            .scores
            .iter()
            .any(|(clock, score)| *clock == 810.0 && *score > 0.0)
    );
}

#[test]
fn pico_curto_nao_interrompe() {
    let mut explorer = explorer();
    let temp = |clock: f64, since: f64| {
        if clock > 1000.0 && (30.0..34.0).contains(&since) {
            77.5
        } else {
            74.0
        }
    };
    run(&mut explorer, 0.4, 2.0, &rate, &temp);
    assert!(
        explorer
            .scores
            .iter()
            .any(|(clock, score)| *clock == 6801.0 && *score > 0.0)
    );
}
