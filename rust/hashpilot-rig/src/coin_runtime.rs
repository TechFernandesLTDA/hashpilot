//! Moeda ativa do rig e troca automática pelo maior lucro (uma moeda por vez).
//!
//! Lê `settings.json` a cada avaliação:
//!
//! ```json
//! "coins": {"qtc": {"enabled": true, "wallet": "qz…", "pool": "qtc.kryptex.network:7049"}},
//! "auto_switch": {"enabled": true, "hysteresis_pct": 10, "confirm_minutes": 15,
//!                 "min_dwell_minutes": 60, "max_data_age_minutes": 30},
//! "coin": "prl",
//! "electricity_price_brl_kwh": 1.0
//! ```
//!
//! A Pearl usa a carteira e a pool de sempre (com o proxy de contribuição); as outras
//! moedas usam o próprio endereço e a pool da Kryptex, sem proxy. Moeda sem endereço
//! válido nunca é escolhida. Hashrate e potência de cada moeda são MEDIDOS nesta placa
//! enquanto ela minera; antes da primeira medição só a RTX 3070 tem uma estimativa
//! declarada (ver [`hashpilot_core::coins`]). O estado, as medições e as trocas ficam
//! em `coin-switch.json` na pasta de estado, para o painel.
//!
//! Este módulo não mexe em clock, potência, ventoinha nem alvo térmico. Na troca, só
//! guarda a memória do explorador de clock de memória por moeda (a pontuação em TH/s
//! da Pearl não serve para a Quantus), com o controlador parado.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hashpilot_core::coin_switch::{CoinView, Decision, Policy, State, decide};
use hashpilot_core::coins::{self, COINS, CoinProfile, DEFAULT_COIN};
use serde_json::{Map, Value, json};

use crate::coin_market::MarketFeed;

pub const STATE_FILE: &str = "coin-switch.json";
/// Intervalo entre avaliações do comutador.
pub const EVALUATE_EVERY: f64 = 60.0;
/// Depois de iniciar uma moeda, espera isto antes de medir (partida e 15 min de média).
pub const WARMUP_SECONDS: f64 = 15.0 * 60.0;
const HISTORY_LIMIT: usize = 50;
/// Padrão de `auto_switch.connect_timeout_minutes`: moeda que não tem share aceito
/// neste tempo depois de iniciar é tida como com falha (pool recusou, sem conexão).
pub const CONNECT_TIMEOUT_MINUTES: f64 = 10.0;
/// Padrão de `auto_switch.failure_cooldown_minutes`: por quanto tempo a moeda com
/// falha fica fora da escolha (automática e manual). `0` libera na hora.
pub const FAILURE_COOLDOWN_MINUTES: f64 = 360.0;
const MEMORY_KEYS: [&str; 3] = ["memory_mhz", "memory_scores", "memory_explored_at"];

/// Hashrate e potência médios medidos nesta máquina para uma moeda.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub hashrate_hs: f64,
    pub power_w: f64,
    pub samples: u64,
    pub at: f64,
}

/// Como o minerador deve ser iniciado para a moeda ativa (`None` = Pearl de sempre).
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchCoin {
    pub ticker: String,
    pub algorithm: String,
    pub pool: String,
    pub wallet: String,
}

/// Troca a executar pelo gerenciador.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub from: String,
    pub to: String,
    pub reason: String,
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .filter(|value: &f64| value.is_finite())
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

/// Endereço configurado para a moeda (Pearl: a carteira principal).
pub fn coin_wallet(settings: &Value, coin: &CoinProfile) -> Option<String> {
    let text = if coin.ticker == DEFAULT_COIN {
        settings["wallet"].as_str()
    } else {
        settings["coins"][coin.ticker]["wallet"].as_str()
    }?
    .trim()
    .to_owned();
    coins::valid_address(coin.ticker, &text).then_some(text)
}

/// Moeda habilitada e com endereço válido. A Pearl é sempre elegível quando tem carteira.
pub fn eligible(settings: &Value, coin: &CoinProfile) -> bool {
    let enabled =
        coin.ticker == DEFAULT_COIN || settings["coins"][coin.ticker]["enabled"] == json!(true);
    enabled && coin_wallet(settings, coin).is_some()
}

pub fn policy(settings: &Value) -> Policy {
    let base = Policy::default();
    let section = &settings["auto_switch"];
    let minutes = |key: &str, fallback: f64| {
        number(&section[key])
            .filter(|value| *value >= 0.0 && *value <= 7.0 * 24.0 * 60.0)
            .map_or(fallback, |value| value * 60.0)
    };
    Policy {
        hysteresis_pct: number(&section["hysteresis_pct"])
            .filter(|value| (0.0..=500.0).contains(value))
            .unwrap_or(base.hysteresis_pct),
        confirm_seconds: minutes("confirm_minutes", base.confirm_seconds),
        min_dwell_seconds: minutes("min_dwell_minutes", base.min_dwell_seconds),
        max_data_age_seconds: minutes("max_data_age_minutes", base.max_data_age_seconds)
            .max(6.0 * 60.0),
    }
}

/// Liga a troca automática por padrão; `"auto_switch": {"enabled": false}` desliga e
/// usa a escolha manual de `"coin"`.
fn minutes(settings: &Value, key: &str, default: f64) -> f64 {
    number(&settings["auto_switch"][key])
        .filter(|value| *value >= 0.0)
        .unwrap_or(default)
        * 60.0
}

pub fn auto_enabled(settings: &Value) -> bool {
    settings["auto_switch"]["enabled"] != json!(false)
}

pub struct CoinSwitcher {
    state_path: PathBuf,
    settings_path: PathBuf,
    feed: MarketFeed,
    pub state: State,
    pub measured: BTreeMap<String, Measured>,
    history: Vec<Value>,
    /// Moedas que não conectaram: código → instante da falha.
    pub failed: BTreeMap<String, f64>,
    last_eval: Option<f64>,
    last_decision: Value,
    /// Só calcula (comando `hashpilot coins status`): não grava `coin-switch.json`.
    pub read_only: bool,
}

impl CoinSwitcher {
    pub fn new(state_dir: &Path, settings_path: &Path, feed: MarketFeed, now: f64) -> Self {
        let state_path = state_dir.join(STATE_FILE);
        let saved = read_json(&state_path);
        let mut state = State::new(now);
        if let Some(active) = saved["active"].as_str().and_then(coins::profile) {
            state.active = active.ticker.to_owned();
            state.active_since = number(&saved["active_since"]).unwrap_or(now);
        }
        let measured = saved["measured"]
            .as_object()
            .map(|map| {
                map.iter()
                    .filter_map(|(ticker, item)| {
                        Some((
                            ticker.clone(),
                            Measured {
                                hashrate_hs: number(&item["hashrate_hs"])?,
                                power_w: number(&item["power_w"])?,
                                samples: item["samples"].as_u64().unwrap_or(1),
                                at: number(&item["at"]).unwrap_or(0.0),
                            },
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let history = saved["history"].as_array().cloned().unwrap_or_default();
        let failed = saved["failed_at"]
            .as_object()
            .map(|map| {
                map.iter()
                    .filter_map(|(ticker, at)| Some((ticker.clone(), number(at)?)))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            state_path,
            settings_path: settings_path.to_owned(),
            feed,
            state,
            measured,
            history,
            failed,
            last_eval: None,
            last_decision: Value::Null,
            read_only: false,
        }
    }

    fn settings(&self) -> Value {
        read_json(&self.settings_path)
    }

    /// Perfil de partida do minerador para a moeda ativa, ou `None` para a Pearl.
    pub fn launch_coin(&self, settings: &Value) -> Option<LaunchCoin> {
        let coin = coins::profile(&self.state.active)?;
        if coin.ticker == DEFAULT_COIN || !eligible(settings, coin) {
            return None;
        }
        let pool = settings["coins"][coin.ticker]["pool"]
            .as_str()
            .map(str::trim)
            .filter(|pool| valid_pool(pool))
            .unwrap_or(coin.default_pool)
            .to_owned();
        Some(LaunchCoin {
            ticker: coin.ticker.into(),
            algorithm: coin.algorithm.into(),
            pool,
            wallet: coin_wallet(settings, coin)?,
        })
    }

    /// Mede a moeda ativa a partir dos snapshots do ciclo (soma das GPUs minerando).
    pub fn observe(
        &mut self,
        entries: &Map<String, Value>,
        snapshots: &Map<String, Value>,
        now: f64,
    ) {
        if now - self.state.active_since < WARMUP_SECONDS {
            return;
        }
        let mut hashrate = 0.0;
        let mut power = 0.0;
        let mut running = 0;
        for (uuid, entry) in entries {
            if entry["miner_running"] != json!(true) || entry["managed"] != json!(true) {
                continue;
            }
            if entry["coin"].as_str().unwrap_or(DEFAULT_COIN) != self.state.active {
                return;
            }
            let started = number(&entry["started_at"]).unwrap_or(now);
            if now - started < WARMUP_SECONDS {
                return;
            }
            let Some(snapshot) = snapshots.get(uuid) else {
                return;
            };
            let miner = &snapshot["miner"];
            let fresh =
                number(&miner["hashrate_at"]).is_some_and(|at| (0.0..=180.0).contains(&(now - at)));
            let rate = number(&miner["average_15m"]).or_else(|| number(&miner["hashrate"]));
            let watts = number(&snapshot["gpu"]["power.draw"]);
            match (fresh, rate, watts) {
                (true, Some(rate), Some(watts)) if rate > 0.0 && watts > 0.0 => {
                    hashrate += rate * 1e12;
                    power += watts;
                    running += 1;
                }
                _ => return,
            }
        }
        if running == 0 {
            return;
        }
        let entry = self
            .measured
            .entry(self.state.active.clone())
            .or_insert(Measured {
                hashrate_hs: hashrate,
                power_w: power,
                samples: 0,
                at: now,
            });
        // Média móvel lenta: ~1 h de amostras de 1 min pesa a maior parte.
        let weight = 1.0 / ((entry.samples + 1).min(60) as f64);
        entry.hashrate_hs += (hashrate - entry.hashrate_hs) * weight;
        entry.power_w += (power - entry.power_w) * weight;
        entry.samples += 1;
        entry.at = now;
    }

    /// Hashrate (H/s) e potência (W) usados para estimar a receita da moeda, e a origem.
    fn performance(
        &self,
        coin: &CoinProfile,
        entries: &Map<String, Value>,
    ) -> Option<(f64, f64, &'static str)> {
        if let Some(measured) = self.measured.get(coin.ticker) {
            return Some((measured.hashrate_hs, measured.power_w, "medido"));
        }
        // Sem medição: só uma única RTX 3070 tem estimativa declarada.
        let managed: Vec<&Value> = entries
            .values()
            .filter(|entry| entry["managed"] == json!(true) && entry["enabled"] == json!(true))
            .collect();
        let single_3070 = managed.len() == 1
            && managed[0]["name"]
                .as_str()
                .is_some_and(|name| name.contains("RTX 3070"));
        single_3070.then_some((
            coin.rtx3070_estimate_hs,
            coin.rtx3070_estimate_w,
            "estimado",
        ))
    }

    /// Moeda marcada com falha e ainda dentro do período de bloqueio.
    fn is_failed(&self, ticker: &str, settings: &Value, now: f64) -> bool {
        let cooldown = minutes(
            settings,
            "failure_cooldown_minutes",
            FAILURE_COOLDOWN_MINUTES,
        );
        self.failed
            .get(ticker)
            .is_some_and(|at| now >= *at && now - at < cooldown)
    }

    /// Moeda ativa (fora a Pearl) que não teve nenhum share aceito no prazo depois de
    /// iniciar: marca a falha e volta para a moeda anterior (ou a Pearl).
    fn check_connection(
        &mut self,
        settings: &Value,
        entries: &Map<String, Value>,
        snapshots: &Map<String, Value>,
        now: f64,
    ) -> Option<Switch> {
        let active = self.state.active.clone();
        if active == DEFAULT_COIN {
            return None;
        }
        let timeout = minutes(settings, "connect_timeout_minutes", CONNECT_TIMEOUT_MINUTES);
        let mining: Vec<(&String, &Value)> = entries
            .iter()
            .filter(|(_, entry)| {
                entry["managed"] == json!(true)
                    && entry["enabled"] == json!(true)
                    && entry["coin"].as_str() == Some(active.as_str())
            })
            .collect();
        // Sem nenhuma GPU iniciada com a moeda ainda: espera o dobro antes de desistir.
        let (reference, limit) = if mining.is_empty() {
            (self.state.active_since, timeout * 2.0)
        } else {
            let started = mining
                .iter()
                .filter_map(|(_, entry)| number(&entry["started_at"]))
                .fold(self.state.active_since, f64::max);
            (started, timeout)
        };
        let shared = mining.iter().any(|(uuid, _)| {
            snapshots
                .get(*uuid)
                .and_then(|snapshot| number(&snapshot["miner"]["last_share_at"]))
                .is_some_and(|at| at >= reference)
        });
        if shared || now - reference < limit {
            return None;
        }
        self.failed.insert(active.clone(), now);
        let previous = self
            .history
            .iter()
            .rev()
            .find(|item| item["to"].as_str() == Some(active.as_str()))
            .and_then(|item| item["from"].as_str())
            .and_then(coins::profile)
            .filter(|coin| {
                coin.ticker != active
                    && eligible(settings, coin)
                    && !self.is_failed(coin.ticker, settings, now)
            })
            .map_or(DEFAULT_COIN, |coin| coin.ticker)
            .to_owned();
        let reason = format!(
            "{} sem share aceito em {:.0} min (pool recusou ou sem conexão); volta para {} e {} fica fora da escolha por {:.0} min",
            active.to_uppercase(),
            limit / 60.0,
            previous.to_uppercase(),
            active.to_uppercase(),
            minutes(
                settings,
                "failure_cooldown_minutes",
                FAILURE_COOLDOWN_MINUTES
            ) / 60.0,
        );
        self.state.active = previous.clone();
        self.state.active_since = now;
        self.state.candidate = None;
        self.state.candidate_since = None;
        Some(Switch {
            from: active,
            to: previous,
            reason,
        })
    }

    /// Avalia (no máximo a cada [`EVALUATE_EVERY`]) e devolve a troca a fazer, se houver.
    pub fn tick(
        &mut self,
        entries: &Map<String, Value>,
        snapshots: &Map<String, Value>,
        now: f64,
    ) -> Option<Switch> {
        if self
            .last_eval
            .is_some_and(|at| now - at < EVALUATE_EVERY && now >= at)
        {
            return None;
        }
        self.last_eval = Some(now);
        self.observe(entries, snapshots, now);
        let settings = self.settings();
        let auto = auto_enabled(&settings);
        if let Some(change) = self.check_connection(&settings, entries, snapshots, now) {
            self.last_decision = json!({"at": now, "auto": auto, "target": change.to,
                "switch": true, "reason": change.reason, "failure": change.from});
            self.record(&change, auto, now);
            self.persist(now);
            return Some(change);
        }
        let markets = self.feed.snapshot();
        let tariff = number(&settings["electricity_price_brl_kwh"]).filter(|price| *price >= 0.0);
        let from = self.state.active.clone();
        let mut details = Map::new();
        let views: Vec<CoinView> = COINS
            .iter()
            .map(|coin| {
                let market = markets
                    .get(coin.ticker)
                    .and_then(|result| result.as_ref().ok());
                let performance = self.performance(coin, entries);
                let revenue = match (market, performance) {
                    (Some(market), Some((rate, _, _))) => {
                        coins::revenue_brl_day(coin, market, rate)
                    }
                    _ => None,
                };
                let error = markets
                    .get(coin.ticker)
                    .and_then(|result| result.as_ref().err().cloned());
                let failed = self.is_failed(coin.ticker, &settings, now);
                let usable = eligible(&settings, coin) && !failed;
                details.insert(
                    coin.ticker.into(),
                    json!({
                        "name": coin.name,
                        "eligible": usable,
                        "failed_at": failed.then(|| self.failed.get(coin.ticker).copied()).flatten(),
                        "wallet_configured": coin_wallet(&settings, coin).is_some(),
                        "hashrate": performance.map(|(rate, _, _)| rate * coin.display_factor),
                        "hashrate_unit": coin.display_unit,
                        "power_w": performance.map(|(_, watts, _)| watts),
                        "performance_source": performance.map(|(_, _, source)| source),
                        "price_brl": market.map(|market| market.price_brl),
                        "market_error": error,
                    }),
                );
                CoinView {
                    ticker: coin.ticker.into(),
                    eligible: usable,
                    revenue_brl_day: revenue,
                    power_w: performance.map(|(_, watts, _)| watts),
                    data_at: market.map(|market| market.fetched_at),
                }
            })
            .collect();
        let decision = if auto {
            decide(&views, tariff, &policy(&settings), &mut self.state, now)
        } else {
            self.manual(&settings, &views, tariff, now)
        };
        self.last_decision = decision_json(&decision, auto, now, &details);
        let switch = decision.switch.then(|| Switch {
            from: from.clone(),
            to: decision.target.clone(),
            reason: decision.reason.clone(),
        });
        if let Some(change) = &switch {
            self.record(change, auto, now);
        }
        self.persist(now);
        switch
    }

    fn record(&mut self, change: &Switch, auto: bool, now: f64) {
        self.history
            .push(json!({"at": now, "from": change.from, "to": change.to,
            "reason": change.reason, "auto": auto}));
        if self.history.len() > HISTORY_LIMIT {
            let excess = self.history.len() - HISTORY_LIMIT;
            self.history.drain(..excess);
        }
    }

    /// Escolha manual: a moeda de `"coin"` se for elegível, senão a Pearl.
    fn manual(
        &mut self,
        settings: &Value,
        views: &[CoinView],
        tariff: Option<f64>,
        now: f64,
    ) -> Decision {
        let wanted = settings["coin"]
            .as_str()
            .and_then(coins::profile)
            .filter(|coin| eligible(settings, coin) && !self.is_failed(coin.ticker, settings, now))
            .map_or(DEFAULT_COIN, |coin| coin.ticker);
        // Reaproveita o cálculo do comutador só para exibir os números.
        let mut scratch = self.state.clone();
        let mut shown = decide(views, tariff, &Policy::default(), &mut scratch, now);
        shown.switch = wanted != self.state.active;
        shown.target = wanted.to_owned();
        shown.reason = if shown.switch {
            format!("Escolha manual: {}", wanted.to_uppercase())
        } else {
            format!(
                "Escolha manual: {} (troca automática desligada)",
                wanted.to_uppercase()
            )
        };
        if shown.switch {
            self.state.active = wanted.to_owned();
            self.state.active_since = now;
        }
        self.state.candidate = None;
        self.state.candidate_since = None;
        shown
    }

    /// Última decisão calculada (o mesmo bloco gravado em `coin-switch.json`).
    pub fn last_decision(&self) -> &Value {
        &self.last_decision
    }

    pub fn persist(&self, now: f64) {
        if self.read_only {
            return;
        }
        let measured: Map<String, Value> = self
            .measured
            .iter()
            .map(|(ticker, item)| {
                (
                    ticker.clone(),
                    json!({"hashrate_hs": item.hashrate_hs, "power_w": item.power_w,
                    "samples": item.samples, "at": item.at}),
                )
            })
            .collect();
        let payload = json!({
            "active": self.state.active, "active_since": self.state.active_since,
            "candidate": self.state.candidate, "candidate_since": self.state.candidate_since,
            "measured": measured, "history": self.history, "failed_at": self.failed, "last_decision": self.last_decision,
            "updated_at": now,
        });
        let _ = crate::fsutil::atomic_json(&self.state_path, &payload, false, false);
    }
}

fn valid_pool(pool: &str) -> bool {
    let Some((host, port)) = pool.rsplit_once(':') else {
        return false;
    };
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && port.parse::<u16>().is_ok_and(|port| port > 0)
}

fn decision_json(decision: &Decision, auto: bool, now: f64, details: &Map<String, Value>) -> Value {
    let scored: Map<String, Value> = decision
        .scored
        .iter()
        .map(|item| {
            let mut value = details
                .get(&item.ticker)
                .cloned()
                .unwrap_or_else(|| json!({}));
            value["fresh"] = json!(item.fresh);
            value["revenue_brl_day"] = json!(item.revenue_brl_day);
            value["energy_brl_day"] = json!(item.energy_brl_day);
            value["profit_brl_day"] = json!(item.profit_brl_day);
            (item.ticker.clone(), value)
        })
        .collect();
    json!({"at": now, "auto": auto, "target": decision.target, "switch": decision.switch,
        "reason": decision.reason, "energy_included": decision.energy_included, "coins": scored})
}

/// Guarda o estado do explorador de memória da moeda que sai e restaura o da que entra
/// (`thermal-target.json` da GPU). Chamar só com o controlador da GPU parado.
pub fn swap_memory_state(gpu_log_dir: &Path, from: &str, to: &str) -> Result<(), String> {
    let path = gpu_log_dir.join("thermal-target.json");
    let Some(mut data) = read_json(&path).as_object().cloned() else {
        return Ok(());
    };
    let mut saved = data
        .get("coin_memory")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let outgoing: Map<String, Value> = MEMORY_KEYS
        .iter()
        .filter_map(|key| data.remove(*key).map(|value| ((*key).to_owned(), value)))
        .collect();
    saved.insert(from.to_owned(), Value::Object(outgoing));
    if let Some(incoming) = saved
        .remove(to)
        .and_then(|value| value.as_object().cloned())
    {
        for (key, value) in incoming {
            data.insert(key, value);
        }
    }
    data.insert("coin_memory".into(), Value::Object(saved));
    data.insert("coin".into(), json!(to));
    crate::fsutil::atomic_json(&path, &Value::Object(data), true, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coin_market::Snapshot;
    use hashpilot_core::coins::Market;

    const QTC: &str = "qzmqodsKBTc4KPPjnyio5icPsEj8tb77hZB37bR82VaszSVq1";

    fn folder(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("hashpilot-coins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn market(at: f64) -> Snapshot {
        let mut snapshot = Snapshot::new();
        snapshot.insert(
            "prl".into(),
            Ok(Market {
                net_hashrate_hs: 1.04e20,
                daily_emission: 942369.4,
                pool_fee: 0.03,
                price_brl: 8.05,
                fetched_at: at,
            }),
        );
        snapshot.insert(
            "qtc".into(),
            Ok(Market {
                net_hashrate_hs: 4.3e13,
                daily_emission: 1896.4,
                pool_fee: 0.03,
                price_brl: 366.0,
                fetched_at: at,
            }),
        );
        snapshot
    }

    fn entries() -> Map<String, Value> {
        let mut map = Map::new();
        map.insert(
            "GPU-1".into(),
            json!({"managed": true, "enabled": true, "miner_running": true,
            "name": "NVIDIA GeForce RTX 3070", "started_at": 0.0, "coin": "prl"}),
        );
        map
    }

    fn write_settings(dir: &Path, settings: Value) -> PathBuf {
        let path = dir.join("settings.json");
        std::fs::write(&path, settings.to_string()).unwrap();
        path
    }

    #[test]
    fn coin_without_wallet_is_never_launched_or_chosen() {
        let dir = folder("sem-carteira");
        let settings = json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET,
            "coins": {"qtc": {"enabled": true, "wallet": ""}}, "electricity_price_brl_kwh": 1.0,
            "auto_switch": {"confirm_minutes": 0, "min_dwell_minutes": 0}});
        let path = write_settings(&dir, settings.clone());
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(market(10_000.0)), 0.0);
        assert!(switcher.tick(&entries(), &Map::new(), 10_000.0).is_none());
        assert_eq!(switcher.state.active, "prl");
        assert!(switcher.launch_coin(&settings).is_none());
        let saved = read_json(&dir.join(STATE_FILE));
        assert_eq!(
            saved["last_decision"]["coins"]["qtc"]["wallet_configured"],
            json!(false)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn switches_to_quantus_with_wallet_and_records_history() {
        let dir = folder("troca");
        let settings = json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET,
            "coins": {"qtc": {"enabled": true, "wallet": QTC}}, "electricity_price_brl_kwh": 1.0,
            "auto_switch": {"hysteresis_pct": 10, "confirm_minutes": 0, "min_dwell_minutes": 0}});
        let path = write_settings(&dir, settings.clone());
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(market(10_000.0)), 0.0);
        // Estimativas da RTX 3070: PRL ≈ 5,4 − 4,08; QTC ≈ 5,6 − 2,88 → QTC bem à frente.
        let change = switcher
            .tick(&entries(), &Map::new(), 10_000.0)
            .expect("troca");
        assert_eq!((change.from.as_str(), change.to.as_str()), ("prl", "qtc"));
        let launch = switcher.launch_coin(&settings).unwrap();
        assert_eq!(launch.algorithm, "quantus");
        assert_eq!(launch.pool, "qtc.kryptex.network:7049");
        assert_eq!(launch.wallet, QTC);
        let saved = read_json(&dir.join(STATE_FILE));
        assert_eq!(saved["active"], json!("qtc"));
        assert_eq!(saved["history"][0]["to"], json!("qtc"));
        assert_eq!(
            saved["last_decision"]["coins"]["qtc"]["performance_source"],
            json!("estimado")
        );
        // Reabrir o serviço preserva a moeda ativa.
        let reopened =
            CoinSwitcher::new(&dir, &path, MarketFeed::fixed(market(10_000.0)), 20_000.0);
        assert_eq!(reopened.state.active, "qtc");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn market_outage_falls_back_to_pearl() {
        let dir = folder("queda");
        let settings = json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET,
            "coins": {"qtc": {"enabled": true, "wallet": QTC}}});
        let path = write_settings(&dir, settings);
        let mut down = Snapshot::new();
        down.insert("qtc".into(), Err("HTTP 503".into()));
        down.insert("prl".into(), Err("HTTP 503".into()));
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(down), 0.0);
        switcher.state.active = "qtc".into();
        // Recém-trocada (dentro do prazo de conexão): o recuo vem da falta de dados.
        switcher.state.active_since = 4_900.0;
        let change = switcher
            .tick(&entries(), &Map::new(), 5_000.0)
            .expect("recuo");
        assert_eq!(change.to, "prl");
        assert!(change.reason.contains("Recuo"), "{}", change.reason);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn manual_mode_follows_the_chosen_coin_only_when_eligible() {
        let dir = folder("manual");
        let settings = json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET, "coin": "qtc",
            "auto_switch": {"enabled": false}, "coins": {"qtc": {"enabled": true, "wallet": QTC}}});
        let path = write_settings(&dir, settings);
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(Snapshot::new()), 0.0);
        assert_eq!(
            switcher.tick(&entries(), &Map::new(), 100.0).unwrap().to,
            "qtc"
        );
        write_settings(
            &dir,
            json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET, "coin": "qtc",
            "auto_switch": {"enabled": false}, "coins": {"qtc": {"enabled": false, "wallet": QTC}}}),
        );
        assert_eq!(
            switcher.tick(&entries(), &Map::new(), 200.0).unwrap().to,
            "prl"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn measurement_replaces_the_estimate_after_warmup() {
        let dir = folder("medicao");
        let path = write_settings(
            &dir,
            json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET}),
        );
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(market(0.0)), 0.0);
        let mut snapshots = Map::new();
        snapshots.insert(
            "GPU-1".into(),
            json!({"miner": {"hashrate": 78.0, "average_15m": 78.5,
            "hashrate_at": 1000.0}, "gpu": {"power.draw": 169.5}}),
        );
        switcher.observe(&entries(), &snapshots, 500.0);
        assert!(
            switcher.measured.is_empty(),
            "antes do aquecimento não mede"
        );
        switcher.observe(&entries(), &snapshots, 1000.0);
        let measured = &switcher.measured["prl"];
        assert_eq!(measured.hashrate_hs, 78.5e12);
        assert_eq!(measured.power_w, 169.5);
        // GPU de outra moeda no registro: não mistura medições.
        let mut mixed = entries();
        mixed["GPU-1"]["coin"] = json!("qtc");
        switcher.observe(&mixed, &snapshots, 1100.0);
        assert_eq!(switcher.measured["prl"].samples, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn memory_explorer_state_is_kept_per_coin() {
        let dir = folder("memoria");
        let path = dir.join("thermal-target.json");
        std::fs::write(
            &path,
            json!({"gpu_uuid": "GPU-1", "clock_mhz": 1695, "memory_mhz": 5001.0,
            "memory_scores": {"5001": 79.3}, "memory_explored_at": 10.0})
            .to_string(),
        )
        .unwrap();
        swap_memory_state(&dir, "prl", "qtc").unwrap();
        let data = read_json(&path);
        assert_eq!(data["clock_mhz"], json!(1695));
        assert!(data.get("memory_scores").is_none());
        assert_eq!(data["coin_memory"]["prl"]["memory_mhz"], json!(5001.0));
        swap_memory_state(&dir, "qtc", "prl").unwrap();
        let data = read_json(&path);
        assert_eq!(data["memory_scores"]["5001"], json!(79.3));
        assert_eq!(data["coin"], json!("prl"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn coin_without_accepted_share_falls_back_and_stays_blocked() {
        let dir = folder("sem-share");
        let settings = json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET,
            "coins": {"qtc": {"enabled": true, "wallet": QTC}},
            "auto_switch": {"enabled": false}, "coin": "qtc"});
        let path = write_settings(&dir, settings.clone());
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(market(0.0)), 0.0);
        let change = switcher
            .tick(&entries(), &Map::new(), 100.0)
            .expect("manual");
        assert_eq!(change.to, "qtc");
        let mut running = entries();
        running["GPU-1"]["coin"] = json!("qtc");
        running["GPU-1"]["started_at"] = json!(160.0);
        // Conectando: 9 min sem share ainda não é falha.
        let waiting = Map::from_iter([(
            "GPU-1".to_owned(),
            json!({"miner": {"last_share_at": null}}),
        )]);
        assert!(switcher.tick(&running, &waiting, 160.0 + 540.0).is_none());
        // Share de antes da partida não conta; 10 min sem share → volta para a Pearl.
        let old = Map::from_iter([(
            "GPU-1".to_owned(),
            json!({"miner": {"last_share_at": 150.0}}),
        )]);
        let back = switcher.tick(&running, &old, 160.0 + 600.0).expect("recuo");
        assert_eq!((back.from.as_str(), back.to.as_str()), ("qtc", "prl"));
        assert!(back.reason.contains("sem share aceito"));
        // Modo manual pede QTC, mas ela fica bloqueada pelo período de falha.
        assert!(switcher.tick(&entries(), &Map::new(), 2_000.0).is_none());
        assert_eq!(switcher.state.active, "prl");
        let saved = read_json(&dir.join(STATE_FILE));
        assert_eq!(saved["failed_at"]["qtc"], json!(760.0));
        assert_eq!(
            saved["last_decision"]["coins"]["qtc"]["eligible"],
            json!(false)
        );
        // Passado o bloqueio (6 h), a escolha manual volta a valer.
        let again = switcher
            .tick(&entries(), &Map::new(), 760.0 + 6.0 * 3600.0)
            .expect("libera");
        assert_eq!(again.to, "qtc");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn accepted_share_keeps_the_coin() {
        let dir = folder("com-share");
        let settings = json!({"wallet": hashpilot_core::wallet::AUTHOR_WALLET,
            "coins": {"qtc": {"enabled": true, "wallet": QTC}},
            "auto_switch": {"enabled": false}, "coin": "qtc"});
        let path = write_settings(&dir, settings);
        let mut switcher = CoinSwitcher::new(&dir, &path, MarketFeed::fixed(market(0.0)), 0.0);
        switcher
            .tick(&entries(), &Map::new(), 100.0)
            .expect("manual");
        let mut running = entries();
        running["GPU-1"]["coin"] = json!("qtc");
        running["GPU-1"]["started_at"] = json!(160.0);
        let ok = Map::from_iter([(
            "GPU-1".to_owned(),
            json!({"miner": {"last_share_at": 400.0}}),
        )]);
        assert!(switcher.tick(&running, &ok, 5_000.0).is_none());
        assert_eq!(switcher.state.active, "qtc");
        assert!(switcher.failed.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pool_override_is_validated() {
        assert!(valid_pool("qtc-br.kryptex.network:7049"));
        assert!(!valid_pool("qtc.kryptex.network"));
        assert!(!valid_pool("evil host:1"));
        assert!(!valid_pool("x:0"));
    }
}
