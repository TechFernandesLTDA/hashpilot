//! Dados de rede e preço de cada moeda, buscados em segundo plano.
//!
//! Fontes públicas, sem conta: a API da Kryptex Pool (`/{coin}/api/v1/pool/info` para o
//! hashrate da rede e a taxa da pool, `/api/v1/coin/{coin}/info` para a emissão diária)
//! e o preço em R$ da CoinGecko. Uma thread própria busca a cada [`INTERVAL`]; o laço de
//! 2 s do serviço só lê o último resultado. Falha de rede nunca vira número: a moeda
//! fica sem dados e o comutador a tira da disputa (ou recua para a Pearl).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use hashpilot_core::coins::{COINS, CoinProfile, Market};
use serde_json::{Value, json};

/// Intervalo entre buscas.
pub const INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Arquivo com a última leitura (para o painel e diagnóstico).
pub const MARKET_FILE: &str = "coin-market.json";

pub fn pool_info_url(coin: &CoinProfile) -> String {
    format!("https://pool.kryptex.com/{}/api/v1/pool/info", coin.ticker)
}

pub fn coin_info_url(coin: &CoinProfile) -> String {
    format!("https://pool.kryptex.com/api/v1/coin/{}/info", coin.ticker)
}

pub fn price_url() -> String {
    let ids: Vec<&str> = COINS.iter().map(|coin| coin.coingecko_id).collect();
    format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={}&vs_currencies=brl&include_last_updated_at=true",
        ids.join(",")
    )
}

fn positive(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|number| number.is_finite() && *number > 0.0)
}

/// Monta o [`Market`] de uma moeda a partir das três respostas. `None` se faltar algo.
pub fn parse_market(
    coin: &CoinProfile,
    pool_info: &Value,
    coin_info: &Value,
    prices: &Value,
    now: f64,
) -> Result<Market, String> {
    let net = positive(&pool_info["net_hashrate"])
        .ok_or_else(|| "hashrate da rede ausente".to_owned())?;
    let fee = pool_info["fee"]
        .as_f64()
        .filter(|fee| fee.is_finite() && (0.0..1.0).contains(fee))
        .ok_or_else(|| "taxa da pool ausente".to_owned())?;
    let emission = positive(&coin_info["daily_emission"])
        .ok_or_else(|| "emissão diária ausente".to_owned())?;
    let entry = &prices[coin.coingecko_id];
    let price = positive(&entry["brl"]).ok_or_else(|| "preço em R$ ausente".to_owned())?;
    // O preço pode ser mais antigo que a busca: vale o instante mais antigo.
    let price_at = entry["last_updated_at"]
        .as_f64()
        .filter(|at| at.is_finite() && *at > 0.0)
        .map_or(now, |at| at.min(now));
    Ok(Market {
        net_hashrate_hs: net,
        daily_emission: emission,
        pool_fee: fee,
        price_brl: price,
        fetched_at: price_at,
    })
}

/// Último resultado por moeda: dados ou o erro da busca.
pub type Snapshot = BTreeMap<String, Result<Market, String>>;

/// Uma rodada de buscas com um `fetch(url)` qualquer (testável sem rede).
pub fn fetch_all(fetch: &mut dyn FnMut(&str) -> Result<Value, String>, now: f64) -> Snapshot {
    let prices = fetch(&price_url());
    COINS
        .iter()
        .map(|coin| {
            let result = (|| {
                let pool = fetch(&pool_info_url(coin))?;
                let info = fetch(&coin_info_url(coin))?;
                let prices = prices.as_ref().map_err(|error| format!("preço: {error}"))?;
                parse_market(coin, &pool, &info, prices, now)
            })();
            (coin.ticker.to_owned(), result)
        })
        .collect()
}

pub fn snapshot_json(snapshot: &Snapshot, now: f64) -> Value {
    let coins: serde_json::Map<String, Value> = snapshot
        .iter()
        .map(|(ticker, result)| {
            let value = match result {
                Ok(market) => json!({"ok": true, "net_hashrate_hs": market.net_hashrate_hs,
                    "daily_emission": market.daily_emission, "pool_fee": market.pool_fee,
                    "price_brl": market.price_brl, "data_at": market.fetched_at}),
                Err(error) => json!({"ok": false, "error": error}),
            };
            (ticker.clone(), value)
        })
        .collect();
    json!({"fetched_at": now, "coins": coins,
        "sources": ["https://pool.kryptex.com/api", "https://api.coingecko.com/api/v3/simple/price"]})
}

fn epoch() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// Busca periódica em segundo plano; soltar (`drop`) pede para ela parar.
pub struct MarketFeed {
    pub latest: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MarketFeed {
    /// Feed parado (testes): o conteúdo é o que o chamador puser em `latest`.
    pub fn fixed(snapshot: Snapshot) -> Self {
        Self {
            latest: Arc::new(Mutex::new(snapshot)),
            stop: Arc::new(AtomicBool::new(true)),
            handle: None,
        }
    }

    pub fn spawn(state_dir: PathBuf) -> Self {
        let latest = Arc::new(Mutex::new(Snapshot::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, flag) = (latest.clone(), stop.clone());
        let handle = std::thread::Builder::new()
            .name("mercado-moedas".into())
            .spawn(move || {
                loop {
                    let now = epoch();
                    let snapshot = fetch_all(&mut hashpilot_finance::fetch::fetch_json, now);
                    let _ = crate::fsutil::atomic_json(
                        &state_dir.join(MARKET_FILE),
                        &snapshot_json(&snapshot, now),
                        false,
                        false,
                    );
                    if let Ok(mut guard) = shared.lock() {
                        *guard = snapshot;
                    }
                    let deadline = std::time::Instant::now() + INTERVAL;
                    while std::time::Instant::now() < deadline {
                        if flag.load(Ordering::SeqCst) {
                            return;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            })
            .ok();
        Self {
            latest,
            stop,
            handle,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.latest
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl Drop for MarketFeed {
    fn drop(&mut self) {
        // Só pede para parar: uma busca em andamento pode levar até o tempo limite da
        // rede, e o desligamento do serviço não deve esperar por ela. A thread não grava
        // nada além de `coin-market.json` e termina sozinha.
        self.stop.store(true, Ordering::SeqCst);
        drop(self.handle.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hashpilot_core::coins::{PEARL, QUANTUS};

    fn responses(url: &str) -> Result<Value, String> {
        if url.contains("coingecko") {
            return Ok(json!({"quantus": {"brl": 366.0, "last_updated_at": 990.0},
                "pearl-2": {"brl": 8.05, "last_updated_at": 995.0}}));
        }
        if url.ends_with("/qtc/api/v1/pool/info") {
            return Ok(json!({"net_hashrate": 4.3e13, "fee": 0.03}));
        }
        if url.ends_with("/coin/qtc/info") {
            return Ok(json!({"daily_emission": 1896.4}));
        }
        if url.ends_with("/prl/api/v1/pool/info") {
            return Ok(json!({"net_hashrate": 1.04e20, "fee": 0.03}));
        }
        if url.ends_with("/coin/prl/info") {
            return Ok(json!({"daily_emission": 942369.4}));
        }
        Err(format!("inesperado: {url}"))
    }

    #[test]
    fn parses_kryptex_and_coingecko_into_markets() {
        let snapshot = fetch_all(&mut responses, 1000.0);
        let qtc = snapshot["qtc"].as_ref().unwrap();
        assert_eq!(qtc.net_hashrate_hs, 4.3e13);
        assert_eq!(qtc.price_brl, 366.0);
        assert_eq!(qtc.fetched_at, 990.0);
        let prl = snapshot["prl"].as_ref().unwrap();
        assert_eq!(prl.daily_emission, 942369.4);
        assert!(price_url().contains("pearl-2") && price_url().contains("quantus"));
        assert!(pool_info_url(&QUANTUS).starts_with("https://pool.kryptex.com/qtc/"));
        assert!(coin_info_url(&PEARL).ends_with("/coin/prl/info"));
    }

    #[test]
    fn network_failure_becomes_an_error_not_a_number() {
        let mut down = |url: &str| -> Result<Value, String> {
            if url.contains("coingecko") {
                Err("HTTP 429".into())
            } else {
                responses(url)
            }
        };
        let snapshot = fetch_all(&mut down, 1000.0);
        assert!(snapshot["qtc"].as_ref().unwrap_err().contains("429"));
        assert!(snapshot["prl"].is_err());
        let text = snapshot_json(&snapshot, 1000.0);
        assert_eq!(text["coins"]["qtc"]["ok"], json!(false));
        let mut broken = |url: &str| -> Result<Value, String> {
            if url.ends_with("/qtc/api/v1/pool/info") {
                Ok(json!({"net_hashrate": 0, "fee": 0.03}))
            } else {
                responses(url)
            }
        };
        let snapshot = fetch_all(&mut broken, 1000.0);
        assert!(snapshot["qtc"].is_err());
        assert!(snapshot["prl"].is_ok());
    }
}
