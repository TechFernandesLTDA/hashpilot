//! Perfis das moedas que o HashPilot sabe minerar e estimativa de receita.
//!
//! Recurso novo (só em Rust): Pearl (`prl`, algoritmo `pearlhash`) continua sendo a
//! moeda padrão; Quantus (`qtc`, algoritmo `quantus`, hash Poseidon2) entra como
//! segunda opção. As duas são mineradas pelo SRBMiner-MULTI e pagas pela Kryptex Pool.
//! O SRBMiner não minera `pearlhash` e `quantus` ao mesmo tempo (a lista oficial de
//! algoritmos duplos não traz o par), então o rig minera uma moeda por vez.
//!
//! Nada aqui acessa rede ou GPU. Hashrate é sempre em H/s nesta camada; o log do
//! SRBMiner chega normalizado em TH/s ([`crate::miner_log::unit_multiplier`]).

use std::sync::LazyLock;

use regex::Regex;

use crate::wallet::valid_wallet_str;

/// Moeda padrão e de recuo quando faltam dados.
pub const DEFAULT_COIN: &str = "prl";

/// Perfil fixo de uma moeda.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoinProfile {
    /// Código curto, minúsculo, igual ao da Kryptex (`prl`, `qtc`).
    pub ticker: &'static str,
    pub name: &'static str,
    /// Valor de `--algorithm-gpu` do SRBMiner.
    pub algorithm: &'static str,
    /// Servidor padrão da Kryptex Pool (TCP).
    pub default_pool: &'static str,
    /// Identificador na CoinGecko (preço em BRL).
    pub coingecko_id: &'static str,
    /// Taxa do desenvolvedor do SRBMiner para o algoritmo (fração).
    pub miner_fee: f64,
    /// Unidade exibida para o hashrate desta moeda e o fator a partir de H/s.
    pub display_unit: &'static str,
    pub display_factor: f64,
    /// Estimativa inicial para uma RTX 3070 enquanto não há medição nesta placa
    /// (H/s e W). Fonte registrada em `docs/multi-moeda.md`; nunca é tratada como medida.
    pub rtx3070_estimate_hs: f64,
    pub rtx3070_estimate_w: f64,
}

pub const PEARL: CoinProfile = CoinProfile {
    ticker: "prl",
    name: "Pearl",
    algorithm: "pearlhash",
    default_pool: "prl.kryptex.network:7048",
    coingecko_id: "pearl-2",
    miner_fee: 0.02,
    display_unit: "TH/s",
    display_factor: 1e-12,
    rtx3070_estimate_hs: 77e12,
    rtx3070_estimate_w: 170.0,
};

pub const QUANTUS: CoinProfile = CoinProfile {
    ticker: "qtc",
    name: "Quantus",
    algorithm: "quantus",
    default_pool: "qtc.kryptex.network:7049",
    coingecko_id: "quantus",
    miner_fee: 0.02,
    display_unit: "MH/s",
    display_factor: 1e-6,
    rtx3070_estimate_hs: 359e6,
    rtx3070_estimate_w: 120.0,
};

pub const COINS: [CoinProfile; 2] = [PEARL, QUANTUS];

/// Perfil pelo código (aceita maiúsculas).
pub fn profile(ticker: &str) -> Option<&'static CoinProfile> {
    let ticker = ticker.trim().to_ascii_lowercase();
    COINS.iter().find(|coin| coin.ticker == ticker)
}

static QUANTUS_ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    // Endereço SS58 da Quantus: começa com "qz", Base58 (sem 0, O, I, l).
    Regex::new(r"^qz[1-9A-HJ-NP-Za-km-z]{40,60}$").expect("padrão fixo e válido")
});

/// Endereço público de recebimento válido para a moeda. Nunca aceita seed nem chave.
pub fn valid_address(ticker: &str, address: &str) -> bool {
    match profile(ticker).map(|coin| coin.ticker) {
        Some("prl") => valid_wallet_str(address),
        Some("qtc") => QUANTUS_ADDRESS.is_match(address),
        _ => false,
    }
}

/// Tamanho máximo do nome de worker nas moedas de regra estrita: "HashPilot" mais os
/// 8 primeiros caracteres do UUID, o formato confirmado na Kryptex QTC (05/12/2026).
pub const STRICT_WORKER_LEN: usize = 17;

/// Nome de worker aceito pela pool da moeda. A Pearl mantém o nome de sempre (o
/// histórico na Kryptex e a conferência de sucessor dependem dele). A Kryptex QTC
/// recusa a conexão (o SRBMiner fica em "Reconnecting" sem minerar) com qualquer
/// caractere além de letras latinas e números, então as outras moedas recebem só
/// `[A-Za-z0-9]`, com no máximo [`STRICT_WORKER_LEN`] caracteres.
pub fn worker_name(coin: &CoinProfile, raw: &str) -> String {
    if coin.ticker == DEFAULT_COIN {
        return raw.to_owned();
    }
    let clean: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(STRICT_WORKER_LEN)
        .collect();
    if clean.is_empty() {
        "HashPilot".into()
    } else {
        clean
    }
}

/// Dados de rede e mercado de uma moeda num instante.
#[derive(Clone, Debug, PartialEq)]
pub struct Market {
    /// Hashrate da rede em H/s.
    pub net_hashrate_hs: f64,
    /// Emissão diária de moedas da rede.
    pub daily_emission: f64,
    /// Taxa da pool (fração).
    pub pool_fee: f64,
    /// Preço em R$ por moeda.
    pub price_brl: f64,
    /// Instante (epoch, s) da leitura mais antiga que compõe estes dados.
    pub fetched_at: f64,
}

/// Receita estimada em R$/dia para um hashrate em H/s: participação no hashrate da
/// rede vezes a emissão diária, menos a taxa da pool e a do minerador. `None` quando
/// qualquer entrada falta ou é inválida (nunca zero inventado).
pub fn revenue_brl_day(coin: &CoinProfile, market: &Market, hashrate_hs: f64) -> Option<f64> {
    let valid = |value: f64| value.is_finite() && value > 0.0;
    if !(valid(market.net_hashrate_hs)
        && valid(market.daily_emission)
        && valid(market.price_brl)
        && valid(hashrate_hs))
        || !(0.0..1.0).contains(&market.pool_fee)
    {
        return None;
    }
    let coins = hashrate_hs / market.net_hashrate_hs * market.daily_emission;
    let value = coins * (1.0 - market.pool_fee) * (1.0 - coin.miner_fee) * market.price_brl;
    value.is_finite().then_some(value)
}

/// Custo de energia em R$/dia para uma potência média em W.
pub fn energy_brl_day(power_w: f64, price_brl_kwh: f64) -> Option<f64> {
    (power_w.is_finite() && power_w >= 0.0 && price_brl_kwh.is_finite() && price_brl_kwh >= 0.0)
        .then(|| power_w * 24.0 / 1000.0 * price_brl_kwh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn market() -> Market {
        Market {
            net_hashrate_hs: 43e12,
            daily_emission: 1896.4,
            pool_fee: 0.03,
            price_brl: 366.0,
            fetched_at: 0.0,
        }
    }

    #[test]
    fn profiles_cover_both_coins_and_default_is_pearl() {
        assert_eq!(profile("PRL").unwrap().algorithm, "pearlhash");
        assert_eq!(profile("qtc").unwrap().algorithm, "quantus");
        assert!(profile("xmr").is_none());
        assert_eq!(profile(DEFAULT_COIN).unwrap().ticker, "prl");
    }

    #[test]
    fn addresses_are_checked_per_coin() {
        let qtc = "qzmqodsKBTc4KPPjnyio5icPsEj8tb77hZB37bR82VaszSVq1";
        assert!(valid_address("qtc", qtc));
        assert!(!valid_address("prl", qtc));
        assert!(valid_address("prl", crate::wallet::AUTHOR_WALLET));
        assert!(!valid_address("qtc", crate::wallet::AUTHOR_WALLET));
        assert!(!valid_address("qtc", ""));
        assert!(!valid_address("qtc", "qz0OIl"));
        // Seed em palavras nunca passa por endereço.
        assert!(!valid_address(
            "qtc",
            "abandon ability able about above absent absorb"
        ));
        assert!(!valid_address("doge", qtc));
    }

    #[test]
    fn strict_pools_get_a_plain_worker_and_pearl_keeps_its_name() {
        let raw = "HashPilot_bafb0ad5-dd9e-ee1d-a0c0-221c0dfbfc75";
        assert_eq!(worker_name(&QUANTUS, raw), "HashPilotbafb0ad5");
        assert_eq!(worker_name(&PEARL, raw), raw);
        assert_eq!(worker_name(&QUANTUS, "_-_ ç"), "HashPilot");
        assert!(
            worker_name(&QUANTUS, "rig 1 ção")
                .chars()
                .all(|c| c.is_ascii_alphanumeric())
        );
    }

    #[test]
    fn revenue_follows_network_share_and_fees() {
        let value = revenue_brl_day(&QUANTUS, &market(), 359e6).unwrap();
        let expected = 359e6 / 43e12 * 1896.4 * 0.97 * 0.98 * 366.0;
        assert!((value - expected).abs() < 1e-9);
        assert!(value > 5.0 && value < 6.0);
    }

    #[test]
    fn missing_or_invalid_inputs_never_become_zero() {
        let mut broken = market();
        broken.price_brl = 0.0;
        assert_eq!(revenue_brl_day(&QUANTUS, &broken, 359e6), None);
        let mut broken = market();
        broken.net_hashrate_hs = f64::NAN;
        assert_eq!(revenue_brl_day(&QUANTUS, &broken, 359e6), None);
        let mut broken = market();
        broken.pool_fee = 1.0;
        assert_eq!(revenue_brl_day(&QUANTUS, &broken, 359e6), None);
        assert_eq!(revenue_brl_day(&QUANTUS, &market(), 0.0), None);
        assert_eq!(energy_brl_day(170.0, 1.0), Some(4.08));
        assert_eq!(energy_brl_day(-1.0, 1.0), None);
    }
}
