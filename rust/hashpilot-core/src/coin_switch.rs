//! Comutador por lucro: escolhe a moeda a minerar, uma por vez.
//!
//! Decisão pura (sem rede, GPU ou relógio próprio). A cada avaliação recebe, por
//! moeda, se ela é elegível (habilitada e com endereço válido), a receita estimada e
//! a potência; devolve se fica ou troca. Regras:
//!
//! - Moeda sem endereço válido nunca é escolhida.
//! - Dado ausente ou velho tira a moeda da disputa (nunca vira zero).
//! - Se a moeda ativa perde os dados ou a elegibilidade, volta para a Pearl na hora
//!   (recuo seguro), desde que a Pearl seja elegível.
//! - Histerese: só troca se a melhor rende mais que a ativa por `hysteresis_pct` %,
//!   sem interrupção, por `confirm_seconds`, e se a ativa já ficou `min_dwell_seconds`.

use serde::Serialize;

use crate::coins::DEFAULT_COIN;

/// Parâmetros do comutador (vêm de `settings.json` → `auto_switch`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Policy {
    pub hysteresis_pct: f64,
    pub confirm_seconds: f64,
    pub min_dwell_seconds: f64,
    pub max_data_age_seconds: f64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            hysteresis_pct: 10.0,
            confirm_seconds: 15.0 * 60.0,
            min_dwell_seconds: 60.0 * 60.0,
            max_data_age_seconds: 30.0 * 60.0,
        }
    }
}

/// Situação de uma moeda numa avaliação.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CoinView {
    pub ticker: String,
    /// Habilitada e com endereço de recebimento válido.
    pub eligible: bool,
    /// Receita estimada em R$/dia (já com taxas). `None` = sem dados.
    pub revenue_brl_day: Option<f64>,
    /// Potência média em W (medida nesta placa ou estimativa declarada).
    pub power_w: Option<f64>,
    /// Instante (epoch, s) dos dados de mercado usados.
    pub data_at: Option<f64>,
}

/// Estado persistido entre avaliações.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct State {
    pub active: String,
    pub active_since: f64,
    pub candidate: Option<String>,
    pub candidate_since: Option<f64>,
}

impl State {
    pub fn new(now: f64) -> Self {
        Self {
            active: DEFAULT_COIN.into(),
            active_since: now,
            candidate: None,
            candidate_since: None,
        }
    }
}

/// Lucro líquido calculado de uma moeda.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scored {
    pub ticker: String,
    pub eligible: bool,
    pub fresh: bool,
    pub revenue_brl_day: Option<f64>,
    pub energy_brl_day: Option<f64>,
    pub profit_brl_day: Option<f64>,
}

/// Resultado de uma avaliação.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decision {
    /// Moeda que deve estar minerando depois desta avaliação.
    pub target: String,
    pub switch: bool,
    pub reason: String,
    pub scored: Vec<Scored>,
    /// Sem tarifa de energia o lucro é a receita bruta.
    pub energy_included: bool,
}

fn profit(view: &CoinView, tariff: Option<f64>) -> (Option<f64>, Option<f64>) {
    let Some(revenue) = view.revenue_brl_day.filter(|value| value.is_finite()) else {
        return (None, None);
    };
    match tariff {
        None => (None, Some(revenue)),
        Some(price) => match view
            .power_w
            .and_then(|watts| crate::coins::energy_brl_day(watts, price))
        {
            Some(energy) => (Some(energy), Some(revenue - energy)),
            // Com tarifa mas sem potência o custo é desconhecido: fica fora da disputa.
            None => (None, None),
        },
    }
}

fn better(best: f64, active: f64, hysteresis_pct: f64) -> bool {
    let margin = active.abs() * hysteresis_pct / 100.0;
    best > active + margin.max(1e-9)
}

/// Avalia e atualiza `state` (candidato e moeda ativa).
pub fn decide(
    views: &[CoinView],
    tariff: Option<f64>,
    policy: &Policy,
    state: &mut State,
    now: f64,
) -> Decision {
    let tariff = tariff.filter(|price| price.is_finite() && *price >= 0.0);
    let scored: Vec<Scored> = views
        .iter()
        .map(|view| {
            let fresh = view.data_at.is_some_and(|at| {
                at.is_finite() && now - at <= policy.max_data_age_seconds && now - at >= -300.0
            });
            let (energy, value) = profit(view, tariff);
            Scored {
                ticker: view.ticker.clone(),
                eligible: view.eligible,
                fresh,
                revenue_brl_day: view.revenue_brl_day,
                energy_brl_day: energy,
                profit_brl_day: value.filter(|_| fresh),
            }
        })
        .collect();
    let usable = |ticker: &str| {
        scored
            .iter()
            .find(|item| item.ticker == ticker)
            .filter(|item| item.eligible)
            .and_then(|item| item.profit_brl_day)
    };
    let eligible = |ticker: &str| {
        scored
            .iter()
            .any(|item| item.ticker == ticker && item.eligible)
    };
    let finish = |target: &str, reason: String, state: &mut State| {
        let switch = target != state.active;
        if switch {
            state.active = target.to_owned();
            state.active_since = now;
        }
        if switch || reason.starts_with("Sem candidato") {
            state.candidate = None;
            state.candidate_since = None;
        }
        Decision {
            target: target.to_owned(),
            switch,
            reason,
            scored: scored.clone(),
            energy_included: tariff.is_some(),
        }
    };

    let active = state.active.clone();
    let active_profit = usable(&active);
    if active != DEFAULT_COIN && (active_profit.is_none() || !eligible(&active)) {
        if eligible(DEFAULT_COIN) {
            let why = if eligible(&active) {
                "sem dados atuais"
            } else {
                "sem endereço válido ou desativada"
            };
            return finish(
                DEFAULT_COIN,
                format!("Recuo para PRL: {} {why}", active.to_uppercase()),
                state,
            );
        }
        return finish(
            &active,
            "PRL indisponível; moeda atual mantida".into(),
            state,
        );
    }

    let best = scored
        .iter()
        .filter(|item| item.eligible)
        .filter_map(|item| {
            item.profit_brl_day
                .map(|value| (item.ticker.clone(), value))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let Some((best_ticker, best_value)) = best else {
        return finish(
            &active,
            "Sem candidato: faltam dados de mercado ou endereço".into(),
            state,
        );
    };
    if best_ticker == active {
        return finish(
            &active,
            format!(
                "Sem candidato: {} já é a mais rentável",
                active.to_uppercase()
            ),
            state,
        );
    }
    let Some(current) = active_profit else {
        // A ativa (PRL) está sem dados: não troca no escuro.
        return finish(
            &active,
            "Sem candidato: PRL sem dados atuais; nenhuma troca às cegas".into(),
            state,
        );
    };
    if !better(best_value, current, policy.hysteresis_pct) {
        return finish(
            &active,
            format!(
                "Sem candidato: {} não supera {} em {:.0}%",
                best_ticker.to_uppercase(),
                active.to_uppercase(),
                policy.hysteresis_pct
            ),
            state,
        );
    }
    if state.candidate.as_deref() != Some(best_ticker.as_str()) {
        state.candidate = Some(best_ticker.clone());
        state.candidate_since = Some(now);
    }
    let waited = now - state.candidate_since.unwrap_or(now);
    let dwell = now - state.active_since;
    if waited < policy.confirm_seconds {
        return finish(
            &active,
            format!(
                "{} melhor que {}: confirmando ({:.0} de {:.0} min)",
                best_ticker.to_uppercase(),
                active.to_uppercase(),
                waited / 60.0,
                policy.confirm_seconds / 60.0
            ),
            state,
        );
    }
    if dwell < policy.min_dwell_seconds {
        return finish(
            &active,
            format!(
                "{} melhor que {}: aguardando tempo mínimo ({:.0} de {:.0} min)",
                best_ticker.to_uppercase(),
                active.to_uppercase(),
                dwell / 60.0,
                policy.min_dwell_seconds / 60.0
            ),
            state,
        );
    }
    let reason = format!(
        "Troca {} → {}: R$ {:.2}/dia contra R$ {:.2}/dia",
        active.to_uppercase(),
        best_ticker.to_uppercase(),
        best_value,
        current
    );
    finish(&best_ticker, reason, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(ticker: &str, eligible: bool, revenue: Option<f64>, power: f64, at: f64) -> CoinView {
        CoinView {
            ticker: ticker.into(),
            eligible,
            revenue_brl_day: revenue,
            power_w: Some(power),
            data_at: Some(at),
        }
    }

    fn policy() -> Policy {
        Policy {
            hysteresis_pct: 10.0,
            confirm_seconds: 900.0,
            min_dwell_seconds: 3600.0,
            max_data_age_seconds: 1800.0,
        }
    }

    #[test]
    fn switches_only_after_confirmation_and_dwell() {
        let mut state = State::new(0.0);
        let views = |now: f64| {
            vec![
                view("prl", true, Some(5.5), 170.0, now),
                view("qtc", true, Some(6.5), 120.0, now),
            ]
        };
        // Com tarifa 1 R$/kWh: PRL 5,5−4,08=1,42; QTC 6,5−2,88=3,62.
        let first = decide(&views(4000.0), Some(1.0), &policy(), &mut state, 4000.0);
        assert!(!first.switch);
        assert!(first.reason.contains("confirmando"), "{}", first.reason);
        let middle = decide(&views(4600.0), Some(1.0), &policy(), &mut state, 4600.0);
        assert!(!middle.switch);
        let done = decide(&views(4900.0), Some(1.0), &policy(), &mut state, 4900.0);
        assert!(done.switch, "{}", done.reason);
        assert_eq!(done.target, "qtc");
        assert_eq!(state.active, "qtc");
        assert_eq!(state.active_since, 4900.0);
        assert!(done.energy_included);
    }

    #[test]
    fn minimum_dwell_blocks_an_early_switch() {
        let mut state = State::new(0.0);
        let views = |now: f64| {
            vec![
                view("prl", true, Some(5.0), 170.0, now),
                view("qtc", true, Some(8.0), 120.0, now),
            ]
        };
        decide(&views(100.0), None, &policy(), &mut state, 100.0);
        let early = decide(&views(1100.0), None, &policy(), &mut state, 1100.0);
        assert!(!early.switch);
        assert!(early.reason.contains("tempo mínimo"), "{}", early.reason);
        let later = decide(&views(3700.0), None, &policy(), &mut state, 3700.0);
        assert!(later.switch);
        assert!(!later.energy_included);
    }

    #[test]
    fn hysteresis_ignores_small_gains_and_interruption_resets_confirmation() {
        let mut state = State::new(0.0);
        let small = vec![
            view("prl", true, Some(5.0), 170.0, 5000.0),
            view("qtc", true, Some(5.4), 170.0, 5000.0),
        ];
        let result = decide(&small, None, &policy(), &mut state, 5000.0);
        assert!(!result.switch);
        assert_eq!(state.candidate, None);
        let big = |now: f64| {
            vec![
                view("prl", true, Some(5.0), 170.0, now),
                view("qtc", true, Some(6.0), 170.0, now),
            ]
        };
        decide(&big(5000.0), None, &policy(), &mut state, 5000.0);
        assert_eq!(state.candidate_since, Some(5000.0));
        // Ganho some no meio: a contagem recomeça.
        let small_later: Vec<CoinView> = small
            .iter()
            .cloned()
            .map(|mut item| {
                item.data_at = Some(5600.0);
                item
            })
            .collect();
        decide(&small_later, None, &policy(), &mut state, 5600.0);
        assert_eq!(state.candidate, None);
        let again = decide(&big(6000.0), None, &policy(), &mut state, 6000.0);
        assert!(!again.switch);
        assert_eq!(state.candidate_since, Some(6000.0));
    }

    #[test]
    fn coin_without_address_is_never_chosen() {
        let mut state = State::new(0.0);
        let views = |now: f64| {
            vec![
                view("prl", true, Some(5.0), 170.0, now),
                view("qtc", false, Some(50.0), 120.0, now),
            ]
        };
        for now in [10_000.0, 20_000.0, 30_000.0] {
            let result = decide(&views(now), None, &policy(), &mut state, now);
            assert!(!result.switch);
            assert_eq!(result.target, "prl");
        }
    }

    #[test]
    fn missing_or_stale_data_falls_back_to_pearl_immediately() {
        let mut state = State {
            active: "qtc".into(),
            active_since: 9_000.0,
            candidate: None,
            candidate_since: None,
        };
        // Dados da QTC velhos (mais de 30 min): recua sem esperar o tempo mínimo.
        let stale = vec![
            view("prl", true, Some(5.0), 170.0, 9_500.0),
            view("qtc", true, Some(9.0), 120.0, 9_500.0 - 2_000.0),
        ];
        let result = decide(&stale, None, &policy(), &mut state, 9_500.0);
        assert!(result.switch);
        assert_eq!(result.target, "prl");
        assert!(result.reason.contains("Recuo"), "{}", result.reason);

        let mut state = State {
            active: "qtc".into(),
            active_since: 0.0,
            candidate: None,
            candidate_since: None,
        };
        let missing = vec![
            view("prl", true, None, 170.0, 100.0),
            view("qtc", true, None, 120.0, 100.0),
        ];
        let result = decide(&missing, None, &policy(), &mut state, 100.0);
        assert_eq!(result.target, "prl");
        // Endereço removido da moeda ativa também recua.
        let mut state = State {
            active: "qtc".into(),
            active_since: 0.0,
            candidate: None,
            candidate_since: None,
        };
        let removed = vec![
            view("prl", true, Some(5.0), 170.0, 100.0),
            view("qtc", false, Some(9.0), 120.0, 100.0),
        ];
        assert_eq!(
            decide(&removed, None, &policy(), &mut state, 100.0).target,
            "prl"
        );
    }

    #[test]
    fn pearl_without_data_never_switches_blind() {
        let mut state = State::new(0.0);
        let views = vec![
            view("prl", true, None, 170.0, 10_000.0),
            view("qtc", true, Some(9.0), 120.0, 10_000.0),
        ];
        for now in [10_000.0, 12_000.0, 20_000.0] {
            let result = decide(&views, None, &policy(), &mut state, now);
            assert!(!result.switch);
        }
    }

    #[test]
    fn tariff_without_power_keeps_coin_out() {
        let mut state = State::new(0.0);
        let mut qtc = view("qtc", true, Some(20.0), 0.0, 5_000.0);
        qtc.power_w = None;
        let views = vec![view("prl", true, Some(5.0), 170.0, 5_000.0), qtc];
        let result = decide(&views, Some(1.0), &policy(), &mut state, 5_000.0);
        assert!(!result.switch);
        assert_eq!(state.candidate, None);
        assert_eq!(result.scored[1].profit_brl_day, None);
    }
}
