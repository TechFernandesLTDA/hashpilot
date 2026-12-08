//! Cotação da Pearl (PRL) em BRL e USD e recomendação de venda para quem minera.
//!
//! Tudo aqui é determinístico: os indicadores saem do histórico de preços e a ação sai de
//! regras fixas e documentadas (`advise`). A IA, quando configurada, só comenta a saída
//! pronta; nunca escolhe a ação nem a quantidade.
//!
//! Fontes, em ordem: CoinGecko `coins/pearl-2/market_chart` (90 dias, de hora em hora, com
//! volume), o cache local dessas consultas (30 min; até 7 dias se a CoinGecko falhar) e, por
//! último, as cotações que o coletor do HashPilot gravou no `history.sqlite3`. Sem nenhuma
//! delas a ação é "sem dados": dado ausente nunca vira zero.
//!
//! Não é recomendação financeira.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::fetch::Fetcher;

pub const CACHE_FILE: &str = "market-chart-cache.json";
/// Consultas reaproveitadas por 30 min: duas chamadas por meia hora ficam muito abaixo do
/// limite gratuito da CoinGecko.
pub const CACHE_TTL_SECONDS: f64 = 1800.0;
/// Cache vencido ainda serve, com aviso, quando a CoinGecko falha.
pub const STALE_CACHE_MAX_SECONDS: f64 = 7.0 * 86400.0;
pub const DISCLAIMER: &str = "Não é recomendação financeira; o preço da PRL oscila muito.";
const DAY: f64 = 86400.0;
/// Dias de fechamento mínimos para RSI de 14 dias e Bandas de Bollinger de 20 dias.
pub const MIN_DAILY_CLOSES: usize = 15;

pub fn chart_url(currency: &str) -> String {
    format!(
        "https://api.coingecko.com/api/v3/coins/pearl-2/market_chart?vs_currency={currency}&days=90"
    )
}

/// Série de preços e volumes: `(horário em segundos, valor)`, em ordem crescente.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    pub prices: Vec<(f64, f64)>,
    pub volumes: Vec<(f64, f64)>,
}

fn pairs(value: Option<&Value>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let item = item.as_array()?;
                    let stamp = item.first()?.as_f64()?;
                    let value = item.get(1)?.as_f64()?;
                    (stamp.is_finite() && value.is_finite() && value >= 0.0)
                        .then_some((stamp, value))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// Resposta da CoinGecko (`prices`/`total_volumes` em milissegundos) para segundos.
pub fn parse_chart(value: &Value) -> Result<Chart, String> {
    let to_seconds = |points: Vec<(f64, f64)>| -> Vec<(f64, f64)> {
        points.into_iter().map(|(t, v)| (t / 1000.0, v)).collect()
    };
    let prices: Vec<(f64, f64)> = to_seconds(pairs(value.get("prices")))
        .into_iter()
        .filter(|point| point.1 > 0.0)
        .collect();
    if prices.is_empty() {
        return Err("CoinGecko sem série de preços da Pearl".into());
    }
    Ok(Chart {
        prices,
        volumes: to_seconds(pairs(value.get("total_volumes"))),
    })
}

fn chart_json(chart: &Chart) -> Value {
    json!({"prices": chart.prices.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(),
           "volumes": chart.volumes.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>()})
}

fn chart_from_cache(value: &Value) -> Chart {
    Chart {
        prices: pairs(value.get("prices"))
            .into_iter()
            .filter(|point| point.1 > 0.0)
            .collect(),
        volumes: pairs(value.get("volumes")),
    }
}

/// Dados de mercado reunidos e de onde vieram.
#[derive(Clone, Debug, Default)]
pub struct MarketData {
    pub brl: Chart,
    pub usd: Chart,
    /// `coingecko`, `cache`, `cache_antigo`, `historico` ou `nenhuma`.
    pub source: String,
    pub fetched_at: Option<f64>,
    pub notes: Vec<String>,
}

fn read_cache(path: &Path) -> Option<(f64, Chart, Chart)> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let at = value
        .get("fetched_at")?
        .as_f64()
        .filter(|x| x.is_finite())?;
    let brl = chart_from_cache(value.get("brl")?);
    if brl.prices.is_empty() {
        return None;
    }
    let usd = value.get("usd").map(chart_from_cache).unwrap_or_default();
    Some((at, brl, usd))
}

fn write_cache(path: &Path, at: f64, brl: &Chart, usd: &Chart) -> Result<(), String> {
    let body = json!({"version": 1, "fetched_at": at, "source": "coingecko market_chart 90d",
                      "brl": chart_json(brl), "usd": chart_json(usd)});
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, body.to_string()).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())
}

/// Reúne os dados de mercado. `history` só é chamado se CoinGecko e cache falharem.
/// Com `cache`, a consulta bem-sucedida é gravada ali (é o único arquivo que isto escreve).
pub fn load_market(
    fetcher: &Fetcher,
    cache: Option<&Path>,
    now: f64,
    history: impl FnOnce() -> Result<Vec<(f64, f64, Option<f64>)>, String>,
) -> MarketData {
    let cached = cache.and_then(read_cache);
    if let Some((at, brl, usd)) = &cached
        && now - at >= 0.0
        && now - at < CACHE_TTL_SECONDS
    {
        return MarketData {
            brl: brl.clone(),
            usd: usd.clone(),
            source: "cache".into(),
            fetched_at: Some(*at),
            notes: Vec::new(),
        };
    }
    let mut notes = Vec::new();
    match fetcher(&chart_url("brl")).and_then(|value| parse_chart(&value)) {
        Ok(brl) => {
            let usd = match fetcher(&chart_url("usd")).and_then(|value| parse_chart(&value)) {
                Ok(usd) => usd,
                Err(error) => {
                    notes.push(format!("Série em dólar indisponível: {error}"));
                    Chart::default()
                }
            };
            if let Some(path) = cache
                && let Err(error) = write_cache(path, now, &brl, &usd)
            {
                notes.push(format!("Cache não gravado: {error}"));
            }
            return MarketData {
                brl,
                usd,
                source: "coingecko".into(),
                fetched_at: Some(now),
                notes,
            };
        }
        Err(error) => notes.push(format!("CoinGecko indisponível: {error}")),
    }
    if let Some((at, brl, usd)) = cached
        && now - at < STALE_CACHE_MAX_SECONDS
    {
        notes.push(format!(
            "Usando cotações em cache de {:.0} min atrás.",
            (now - at).max(0.0) / 60.0
        ));
        return MarketData {
            brl,
            usd,
            source: "cache_antigo".into(),
            fetched_at: Some(at),
            notes,
        };
    }
    match history() {
        Ok(points) if !points.is_empty() => {
            notes.push(
                "Usando as cotações gravadas pelo HashPilot (sem volume; histórico local).".into(),
            );
            let brl = points.iter().map(|p| (p.0, p.1)).collect();
            let usd = points
                .iter()
                .filter_map(|p| p.2.map(|usd| (p.0, usd)))
                .collect();
            MarketData {
                brl: Chart {
                    prices: brl,
                    volumes: Vec::new(),
                },
                usd: Chart {
                    prices: usd,
                    volumes: Vec::new(),
                },
                source: "historico".into(),
                fetched_at: points.last().map(|p| p.0),
                notes,
            }
        }
        Ok(_) => {
            notes.push("Histórico local sem cotações.".into());
            MarketData {
                source: "nenhuma".into(),
                notes,
                ..MarketData::default()
            }
        }
        Err(error) => {
            notes.push(format!("Histórico local ilegível: {error}"));
            MarketData {
                source: "nenhuma".into(),
                notes,
                ..MarketData::default()
            }
        }
    }
}

/// Cotação do coletor de 60 s (`finance-cache.json`), mais nova que a série horária.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub brl: Option<f64>,
    pub usd: Option<f64>,
    pub at: Option<f64>,
}

fn with_spot(prices: &[(f64, f64)], value: Option<f64>, at: Option<f64>) -> Vec<(f64, f64)> {
    let mut out = prices.to_vec();
    if let (Some(value), Some(at)) = (value.filter(|x| x.is_finite() && *x > 0.0), at)
        && out.last().is_none_or(|last| at > last.0)
    {
        out.push((at, value));
    }
    out
}

/// Fechamento de cada dia (último preço do dia no fuso `offset`, em segundos).
pub fn daily_closes(prices: &[(f64, f64)], offset: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut current_day: Option<i64> = None;
    for &(stamp, price) in prices {
        let day = ((stamp + offset) / DAY).floor() as i64;
        if current_day == Some(day) {
            if let Some(last) = out.last_mut() {
                *last = (stamp, price);
            }
        } else {
            out.push((stamp, price));
            current_day = Some(day);
        }
    }
    out
}

pub fn sma(values: &[f64], period: usize) -> Option<f64> {
    (period > 0 && values.len() >= period)
        .then(|| values[values.len() - period..].iter().sum::<f64>() / period as f64)
}

/// RSI de Wilder: média simples das 14 primeiras variações e suavização exponencial depois.
pub fn rsi(values: &[f64], period: usize) -> Option<f64> {
    if period == 0 || values.len() <= period {
        return None;
    }
    let changes: Vec<f64> = values.windows(2).map(|w| w[1] - w[0]).collect();
    let mut gain = changes[..period].iter().map(|c| c.max(0.0)).sum::<f64>() / period as f64;
    let mut loss = changes[..period].iter().map(|c| (-c).max(0.0)).sum::<f64>() / period as f64;
    for change in &changes[period..] {
        gain = (gain * (period as f64 - 1.0) + change.max(0.0)) / period as f64;
        loss = (loss * (period as f64 - 1.0) + (-change).max(0.0)) / period as f64;
    }
    Some(if loss == 0.0 {
        if gain == 0.0 { 50.0 } else { 100.0 }
    } else {
        100.0 - 100.0 / (1.0 + gain / loss)
    })
}

/// Bandas de Bollinger: média de `period` dias ± 2 desvios-padrão (populacional).
pub fn bollinger(values: &[f64], period: usize) -> Option<(f64, f64, f64)> {
    let mean = sma(values, period)?;
    let window = &values[values.len() - period..];
    let variance = window.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / period as f64;
    let deviation = variance.sqrt();
    Some((mean - 2.0 * deviation, mean, mean + 2.0 * deviation))
}

/// Variação relativa entre o preço atual e o último preço até `now - seconds`.
/// `None` se não houver ponto até 1,5× o intervalo pedido antes da referência.
fn change_since(prices: &[(f64, f64)], now: f64, seconds: f64) -> Option<f64> {
    let current = prices.last()?;
    let reference = now - seconds;
    let before = prices.iter().rfind(|point| point.0 <= reference)?;
    (reference - before.0 <= seconds * 0.5 && before.1 > 0.0).then(|| current.1 / before.1 - 1.0)
}

/// Indicadores calculados sobre a série em reais.
#[derive(Clone, Debug, Default)]
pub struct Indicators {
    pub price_brl: Option<f64>,
    pub price_usd: Option<f64>,
    pub price_at: Option<f64>,
    pub change_24h: Option<f64>,
    pub change_7d: Option<f64>,
    pub change_30d: Option<f64>,
    pub usd_change_24h: Option<f64>,
    pub usd_change_7d: Option<f64>,
    pub usd_change_30d: Option<f64>,
    pub sma7: Option<f64>,
    pub sma30: Option<f64>,
    pub rsi14: Option<f64>,
    pub bollinger: Option<(f64, f64, f64)>,
    pub max60: Option<(f64, f64)>,
    pub min60: Option<(f64, f64)>,
    /// Mínima dos 60 dias sem as últimas 24 h: rompê-la é o sinal de risco.
    pub prior_min60: Option<(f64, f64)>,
    /// Fatia dos fechamentos diários de 60 dias que ficou abaixo ou igual ao preço atual (0–100).
    pub percentile60: Option<f64>,
    /// Posição do preço entre a mínima (0) e a máxima (100) de 60 dias.
    pub range_position60: Option<f64>,
    pub drawdown60: Option<f64>,
    pub volume_ratio: Option<f64>,
    pub daily_closes: usize,
    pub coverage_days: f64,
    /// `alta`, `queda`, `lateral` ou `indefinida`.
    pub trend: &'static str,
}

pub fn indicators(data: &MarketData, spot: Spot, now: f64, offset: f64) -> Indicators {
    let prices = with_spot(&data.brl.prices, spot.brl, spot.at);
    let usd = with_spot(&data.usd.prices, spot.usd, spot.at);
    let mut out = Indicators {
        trend: "indefinida",
        ..Indicators::default()
    };
    let Some(&(at, price)) = prices.last() else {
        return out;
    };
    out.price_brl = Some(price);
    out.price_at = Some(at);
    out.price_usd = usd.last().map(|p| p.1);
    out.change_24h = change_since(&prices, now, DAY);
    out.change_7d = change_since(&prices, now, 7.0 * DAY);
    out.change_30d = change_since(&prices, now, 30.0 * DAY);
    out.usd_change_24h = change_since(&usd, now, DAY);
    out.usd_change_7d = change_since(&usd, now, 7.0 * DAY);
    out.usd_change_30d = change_since(&usd, now, 30.0 * DAY);
    out.coverage_days = (at - prices[0].0).max(0.0) / DAY;

    let closes: Vec<f64> = daily_closes(&prices, offset).iter().map(|p| p.1).collect();
    out.daily_closes = closes.len();
    out.sma7 = sma(&closes, 7);
    out.sma30 = sma(&closes, 30);
    out.rsi14 = rsi(&closes, 14);
    out.bollinger = bollinger(&closes, 20);

    let start = now - 60.0 * DAY;
    let window: Vec<(f64, f64)> = prices.iter().copied().filter(|p| p.0 >= start).collect();
    let pick = |items: &[(f64, f64)], highest: bool| {
        items.iter().copied().reduce(|best, point| {
            if (highest && point.1 > best.1) || (!highest && point.1 < best.1) {
                point
            } else {
                best
            }
        })
    };
    out.max60 = pick(&window, true);
    out.min60 = pick(&window, false);
    let earlier: Vec<(f64, f64)> = window.iter().copied().filter(|p| p.0 < now - DAY).collect();
    out.prior_min60 = pick(&earlier, false);
    if let (Some(max), Some(min)) = (out.max60, out.min60) {
        out.drawdown60 = Some(price / max.1 - 1.0);
        out.range_position60 = Some(if max.1 > min.1 {
            (price - min.1) / (max.1 - min.1) * 100.0
        } else {
            50.0
        });
    }
    let window_closes: Vec<f64> = daily_closes(&window, offset).iter().map(|p| p.1).collect();
    if window_closes.len() >= 2 {
        let previous = &window_closes[..window_closes.len() - 1];
        let below = previous.iter().filter(|close| **close <= price).count();
        out.percentile60 = Some(below as f64 / previous.len() as f64 * 100.0);
    }

    let volumes = daily_closes(&data.brl.volumes, offset);
    if let Some((last_at, last)) = data.brl.volumes.last().copied() {
        let base: Vec<f64> = volumes
            .iter()
            .filter(|p| p.0 < last_at - DAY && p.0 >= last_at - 31.0 * DAY)
            .map(|p| p.1)
            .collect();
        let mean = base.iter().sum::<f64>() / base.len().max(1) as f64;
        if base.len() >= 7 && mean > 0.0 {
            out.volume_ratio = Some(last / mean);
        }
    }

    out.trend = match (out.sma7, out.sma30) {
        (Some(fast), Some(slow)) if fast < slow * 0.98 && price < fast => "queda",
        (Some(fast), Some(slow)) if fast > slow * 1.02 && price > fast => "alta",
        (Some(_), Some(_)) => "lateral",
        _ => "indefinida",
    };
    out
}

/// O que o HashPilot sabe do saldo e dos custos de quem minera.
#[derive(Clone, Debug, Default)]
pub struct Position {
    /// Base das quantidades sugeridas.
    pub holdings_prl: Option<f64>,
    /// `configurado` (`sell_strategy.holdings_prl`) ou `pool_mais_pagamentos`.
    pub holdings_source: String,
    pub pool_prl: Option<f64>,
    pub prl_per_day: Option<f64>,
    /// Preço-alvo do usuário (`sell_strategy.target_price_brl`).
    pub target_price_brl: Option<f64>,
    pub electricity_brl_kwh: Option<f64>,
    pub power_w: Option<f64>,
}

/// Data `dd/mm` no fuso `offset` (segundos a leste de UTC).
pub fn day_month(stamp: f64, offset: f64) -> String {
    let days = ((stamp + offset) / DAY).floor() as i64;
    // Algoritmo civil de Howard Hinnant (dias desde 1970-01-01 → ano, mês, dia).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{day:02}/{month:02}")
}

/// `R$ 1.234,56`.
pub fn brl(value: f64) -> String {
    let text = format!("{:.2}", value.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("{}R$ {grouped},{cents}", if value < 0.0 { "-" } else { "" })
}

fn decimal(value: f64, places: usize) -> String {
    format!("{value:.places$}").replace('.', ",")
}

fn percent(fraction: f64) -> String {
    format!("{}%", decimal(fraction * 100.0, 1))
}

fn round(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor).round() / factor
}

fn num(value: Option<f64>, places: i32) -> Value {
    value
        .filter(|x| x.is_finite())
        .map_or(Value::Null, |x| json!(round(x, places)))
}

/// Ação, quantidade e motivos. Regras, na ordem em que são avaliadas:
///
/// 1. sem cotação → `sem_dados`;
/// 2. menos de 15 fechamentos diários → `parcela` de 10%, confiança baixa;
/// 3. preço abaixo da mínima de 60 dias (sem as últimas 24 h) → `protecao`, 20%, com aviso;
/// 4. sinais de topo (percentil de 60 dias ≥ 80, acima da banda superior, RSI > 70; o
///    preço-alvo do usuário conta como mais um): dois ou mais → `realizar_lucro` de 50%, um →
///    30%, em três parcelas (agora, +5% e +10%);
/// 5. zona de fundo (percentil ≤ 20, RSI < 30 ou preço nos 20% de baixo da faixa de 60 dias) →
///    `segurar`; com custo de energia configurado, `cobrir_energia` (vende só o que paga 30
///    dias de energia);
/// 6. tendência de queda longe do fundo → `parcela` de 10%;
/// 7. neutro → `parcela` de 15% acima da MM30, 10% abaixo.
///
/// A confiança cai um nível com fonte reserva (cache antigo ou histórico local) ou menos de
/// 55 dias de série.
pub fn advise(ind: &Indicators, position: &Position, source: &str, offset: f64) -> Value {
    let mut reasons: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let holdings = position.holdings_prl.filter(|x| x.is_finite() && *x >= 0.0);
    let Some(price) = ind.price_brl else {
        return json!({"action": "sem_dados", "label": "Sem dados de preço", "share_pct": Value::Null,
            "prl": Value::Null, "brl": Value::Null, "usd": Value::Null, "confidence": "nenhuma",
            "reasons": ["Nenhuma cotação disponível (CoinGecko, cache e histórico local)."],
            "warnings": [], "tranches": [], "holdings_prl": num(holdings, 8),
            "holdings_source": position.holdings_source, "energy": Value::Null,
            "target_price_brl": num(position.target_price_brl, 4)});
    };

    // Motivos em linguagem simples, sempre que o dado existe.
    if let (Some(max), Some(drawdown)) = (ind.max60, ind.drawdown60) {
        if drawdown < -0.01 {
            reasons.push(format!(
                "Preço {} abaixo do pico de 60 dias ({} em {}).",
                percent(-drawdown),
                brl(max.1),
                day_month(max.0, offset)
            ));
        } else {
            reasons.push(format!("Preço no pico de 60 dias ({}).", brl(max.1)));
        }
    }
    if let Some(min) = ind.min60 {
        reasons.push(format!(
            "Mínima de 60 dias: {} em {} (preço atual {} acima).",
            brl(min.1),
            day_month(min.0, offset),
            percent(price / min.1 - 1.0)
        ));
    }
    if let Some(position60) = ind.range_position60 {
        reasons.push(format!(
            "Na faixa de 60 dias o preço está em {}% (0 = mínima, 100 = máxima).",
            decimal(position60, 0)
        ));
    }
    if let Some(rsi) = ind.rsi14 {
        let zone = if rsi > 70.0 {
            " (sobrecomprado)"
        } else if rsi < 30.0 {
            " (sobrevendido)"
        } else if rsi < 40.0 {
            " (perto de sobrevendido)"
        } else {
            ""
        };
        reasons.push(format!("RSI de 14 dias: {}{zone}.", decimal(rsi, 0)));
    }
    match ind.trend {
        "queda" => reasons.push("MM7 abaixo da MM30: tendência de queda.".into()),
        "alta" => reasons.push("MM7 acima da MM30: tendência de alta.".into()),
        "lateral" => reasons.push("MM7 e MM30 próximas: mercado lateral.".into()),
        _ => {}
    }
    if let Some(ratio) = ind.volume_ratio {
        if ratio >= 1.5 {
            reasons.push(format!("Volume {}× a média de 30 dias.", decimal(ratio, 1)));
        } else if ratio <= 0.5 {
            reasons.push(format!(
                "Volume fraco ({}× a média de 30 dias).",
                decimal(ratio, 1)
            ));
        }
    }

    let top_signals = [
        ind.percentile60.is_some_and(|p| p >= 80.0),
        ind.bollinger.is_some_and(|b| price > b.2),
        ind.rsi14.is_some_and(|r| r > 70.0),
    ]
    .iter()
    .filter(|signal| **signal)
    .count();
    let target = position
        .target_price_brl
        .filter(|x| x.is_finite() && *x > 0.0);
    let target_hit = target.is_some_and(|t| price >= t);
    if let Some(t) = target {
        if target_hit {
            warnings.push(format!("Preço-alvo de {} atingido.", brl(t)));
        } else {
            reasons.push(format!(
                "Preço-alvo configurado: {} ({} acima do atual).",
                brl(t),
                percent(t / price - 1.0)
            ));
        }
    }
    let near_bottom = ind.percentile60.is_some_and(|p| p <= 20.0)
        || ind.rsi14.is_some_and(|r| r < 30.0)
        || ind.range_position60.is_some_and(|r| r <= 20.0);
    let breakdown = ind.prior_min60.is_some_and(|m| price < m.1);

    let energy_brl_day = match (position.electricity_brl_kwh, position.power_w) {
        (Some(kwh), Some(watts)) if kwh > 0.0 && watts > 0.0 => Some(watts * 24.0 / 1000.0 * kwh),
        _ => None,
    };
    let energy = match position.electricity_brl_kwh {
        Some(kwh) if kwh > 0.0 => {
            json!({"brl_kwh": round(kwh, 4), "power_w": num(position.power_w, 1),
            "brl_day": num(energy_brl_day, 2), "prl_30d": num(energy_brl_day.map(|d| d * 30.0 / price), 8)})
        }
        Some(_) => json!({"brl_kwh": 0.0, "brl_day": 0.0, "prl_30d": 0.0}),
        None => Value::Null,
    };

    let mut confidence: u8 = 2; // 3 alta, 2 média, 1 baixa
    let (action, share, label): (&str, f64, String);
    if ind.daily_closes < MIN_DAILY_CLOSES {
        action = "parcela";
        share = 0.10;
        confidence = 1;
        label = "Vender parcela pequena (10%)".into();
        warnings.push(format!(
            "Histórico curto ({} dias de fechamento): RSI e Bollinger precisam de 15 a 20.",
            ind.daily_closes
        ));
    } else if breakdown {
        action = "protecao";
        share = 0.20;
        label = "Vender parcela de proteção (20%)".into();
        warnings.push(
            "Preço rompeu a mínima de 60 dias: risco de queda maior. Vender uma parcela limita a perda se a queda continuar."
                .into(),
        );
    } else if top_signals + usize::from(target_hit) >= 2 {
        action = "realizar_lucro";
        share = 0.50;
        confidence = 3;
        label = "Realizar lucro: vender 50% em 3 parcelas".into();
    } else if top_signals + usize::from(target_hit) == 1 {
        action = "realizar_lucro";
        share = 0.30;
        label = "Realizar lucro: vender 30% em 3 parcelas".into();
    } else if near_bottom {
        let deep =
            ind.rsi14.is_some_and(|r| r < 30.0) && ind.percentile60.is_some_and(|p| p <= 20.0);
        confidence = if ind.trend == "queda" && deep {
            3
        } else if ind.trend == "queda" {
            2
        } else {
            1
        };
        reasons.push("Preço perto do fundo de 60 dias: vender agora seria vender barato.".into());
        if let Some(prl_30d) = energy_brl_day.map(|d| d * 30.0 / price) {
            action = "cobrir_energia";
            share = holdings
                .filter(|h| *h > 0.0)
                .map_or(0.0, |h| (prl_30d / h).min(1.0));
            label = "Segurar; vender só o que paga 30 dias de energia".into();
        } else {
            action = "segurar";
            share = 0.0;
            label = "Segurar (não vender no fundo)".into();
        }
    } else if ind.trend == "queda" {
        action = "parcela";
        share = 0.10;
        label = "Vender parcela pequena (10%)".into();
    } else {
        action = "parcela";
        share = if ind.sma30.is_some_and(|m| price > m) {
            0.15
        } else {
            0.10
        };
        label = format!("Vender parcela regular ({}%)", (share * 100.0).round());
    }
    if matches!(source, "cache_antigo" | "historico") || ind.coverage_days < 55.0 {
        confidence = confidence.saturating_sub(1).max(1);
    }

    let prl = holdings.map(|h| h * share);
    let usd_price = ind.price_usd;
    let tranches: Vec<Value> = if action == "realizar_lucro" {
        [0.0, 0.05, 0.10]
            .iter()
            .map(|step| {
                json!({"price_brl": round(price * (1.0 + step), 4),
                       "prl": num(prl.map(|p| p / 3.0), 8),
                       "label": if *step == 0.0 { "agora".to_string() } else { format!("se subir {}%", (step * 100.0).round()) }})
            })
            .collect()
    } else {
        Vec::new()
    };
    if holdings.is_none() {
        warnings.push("Saldo de PRL desconhecido: quantidade não calculada.".into());
    }
    json!({
        "action": action,
        "label": label,
        "share_pct": round(share * 100.0, 1),
        "prl": num(prl, 8),
        "brl": num(prl.map(|p| p * price), 2),
        "usd": num(prl.zip(usd_price).map(|(p, u)| p * u), 2),
        "confidence": match confidence { 3 => "alta", 2 => "média", _ => "baixa" },
        "reasons": reasons,
        "warnings": warnings,
        "tranches": tranches,
        "holdings_prl": num(holdings, 8),
        "holdings_source": position.holdings_source,
        "pool_prl": num(position.pool_prl, 8),
        "prl_per_day": num(position.prl_per_day, 4),
        "energy": energy,
        "target_price_brl": num(target, 4),
    })
}

pub fn indicators_json(ind: &Indicators) -> Value {
    let point = |p: Option<(f64, f64)>| {
        p.map_or(Value::Null, |(t, v)| json!({"at": t, "brl": round(v, 4)}))
    };
    let pct = |x: Option<f64>| num(x.map(|f| f * 100.0), 2);
    let mut out = Map::new();
    out.insert("sma7_brl".into(), num(ind.sma7, 4));
    out.insert("sma30_brl".into(), num(ind.sma30, 4));
    out.insert("rsi14".into(), num(ind.rsi14, 1));
    out.insert(
        "bollinger20_brl".into(),
        ind.bollinger.map_or(Value::Null, |(low, mid, high)| {
            json!({"lower": round(low, 4), "middle": round(mid, 4), "upper": round(high, 4)})
        }),
    );
    out.insert("max60".into(), point(ind.max60));
    out.insert("min60".into(), point(ind.min60));
    out.insert("prior_min60".into(), point(ind.prior_min60));
    out.insert("percentile60".into(), num(ind.percentile60, 1));
    out.insert("range_position60".into(), num(ind.range_position60, 1));
    out.insert("drawdown60_pct".into(), pct(ind.drawdown60));
    out.insert("volume_ratio".into(), num(ind.volume_ratio, 2));
    out.insert("daily_closes".into(), json!(ind.daily_closes));
    out.insert("coverage_days".into(), json!(round(ind.coverage_days, 1)));
    out.insert("trend".into(), json!(ind.trend));
    Value::Object(out)
}

pub fn price_json(ind: &Indicators) -> Value {
    let pct = |x: Option<f64>| num(x.map(|f| f * 100.0), 2);
    json!({"brl": num(ind.price_brl, 4), "usd": num(ind.price_usd, 4), "at": num(ind.price_at, 0),
        "change_24h_pct": pct(ind.change_24h), "change_7d_pct": pct(ind.change_7d),
        "change_30d_pct": pct(ind.change_30d), "usd_change_24h_pct": pct(ind.usd_change_24h),
        "usd_change_7d_pct": pct(ind.usd_change_7d), "usd_change_30d_pct": pct(ind.usd_change_30d)})
}

/// Pedido para a IA comentar (só números e a ação já decidida; nada da carteira).
pub fn ai_prompt(report: &Value) -> String {
    let advice = &report["advice"];
    let compact = json!({"preco": report["price"], "indicadores": report["indicators"],
        "motivos": advice["reasons"], "avisos": advice["warnings"]});
    format!(
        "A recomendação JÁ DECIDIDA por regras fixas é: \"{}\" (confiança {}). Ela não pode mudar.
         Dados de mercado da criptomoeda Pearl (PRL):
{compact}

         Escreva no máximo 3 frases curtas em português do Brasil, para um minerador, explicando por que          \"{}\" faz sentido com esses dados. Não recomende outra ação, não invente números e não prometa ganhos.",
        advice["label"].as_str().unwrap_or("?"),
        advice["confidence"].as_str().unwrap_or("?"),
        advice["label"].as_str().unwrap_or("?"),
    )
}

/// Modelos pequenos às vezes contradizem a ação. O comentário é descartado quando sugere o
/// contrário do que as regras decidiram: a IA nunca muda a recomendação, nem no texto.
pub fn ai_comment_agrees(action: &str, comment: &str) -> bool {
    let text = comment.to_lowercase();
    let suggests_selling = [
        "recomenda a venda",
        "recomendar a venda",
        "recomendação de venda",
        "recomendo vender",
        "recomenda vender",
        "vender tudo",
        "venda imediata",
        "vender agora",
        "venda agora",
    ];
    let suggests_holding = [
        "não venda",
        "não vender",
        "recomenda segurar",
        "recomendo segurar",
        "melhor segurar",
        "manter as moedas",
        "aguardar para vender",
    ];
    match action {
        "segurar" | "cobrir_energia" => !suggests_selling.iter().any(|item| text.contains(item)),
        "realizar_lucro" | "parcela" | "protecao" => {
            !suggests_holding.iter().any(|item| text.contains(item))
                && !text.contains("vender tudo")
        }
        _ => false,
    }
}

/// Texto curto para o terminal.
pub fn render_text(report: &Value, offset: f64) -> String {
    let price = &report["price"];
    let advice = &report["advice"];
    let money = |v: &Value| v.as_f64().map_or("N/D".to_string(), brl);
    let change = |v: &Value| {
        v.as_f64().map_or("N/D".to_string(), |x| {
            format!("{}{}%", if x > 0.0 { "+" } else { "" }, decimal(x, 1))
        })
    };
    let mut lines = vec![format!(
        "PRL: {} · US$ {} · {}",
        money(&price["brl"]),
        price["usd"]
            .as_f64()
            .map_or("N/D".to_string(), |x| decimal(x, 4)),
        price["at"]
            .as_f64()
            .map_or("horário N/D".to_string(), |t| format!(
                "cotação de {}",
                day_month(t, offset)
            ))
    )];
    lines.push(format!(
        "Variação: 24 h {} · 7 d {} · 30 d {}",
        change(&price["change_24h_pct"]),
        change(&price["change_7d_pct"]),
        change(&price["change_30d_pct"])
    ));
    lines.push(format!(
        "Recomendação: {} · confiança {}",
        advice["label"].as_str().unwrap_or("?"),
        advice["confidence"].as_str().unwrap_or("?")
    ));
    if let Some(prl) = advice["prl"].as_f64()
        && prl > 0.0
    {
        lines.push(format!(
            "Quantidade: {} PRL ≈ {} (base: {} PRL)",
            decimal(prl, 4),
            money(&advice["brl"]),
            advice["holdings_prl"]
                .as_f64()
                .map_or("N/D".into(), |h| decimal(h, 4))
        ));
    }
    for reason in advice["reasons"].as_array().into_iter().flatten() {
        lines.push(format!("  - {}", reason.as_str().unwrap_or("")));
    }
    for warning in advice["warnings"].as_array().into_iter().flatten() {
        lines.push(format!("  ! {}", warning.as_str().unwrap_or("")));
    }
    if let Some(comment) = report["ai"]["comment"].as_str() {
        lines.push(format!("IA: {comment}"));
    }
    lines.push(DISCLAIMER.into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const NOW: f64 = 1_796_760_000.0; // 08/12/2026 ~17h (UTC-3)
    const OFFSET: f64 = -3.0 * 3600.0;

    /// Série horária de `days` dias terminando em `NOW`, com preço dado por `f(dias atrás)`.
    fn hourly(days: usize, f: impl Fn(f64) -> f64) -> Chart {
        let hours = days * 24;
        let prices = (0..=hours)
            .map(|h| {
                let ago = (hours - h) as f64 / 24.0;
                (NOW - ago * DAY, f(ago))
            })
            .collect();
        let volumes = (0..=hours)
            .map(|h| (NOW - (hours - h) as f64 * 3600.0, 1000.0))
            .collect();
        Chart { prices, volumes }
    }

    fn data(chart: Chart) -> MarketData {
        MarketData {
            brl: chart.clone(),
            usd: Chart {
                prices: chart.prices.iter().map(|p| (p.0, p.1 / 5.7)).collect(),
                volumes: Vec::new(),
            },
            source: "coingecko".into(),
            fetched_at: Some(NOW),
            notes: Vec::new(),
        }
    }

    fn position(holdings: f64) -> Position {
        Position {
            holdings_prl: Some(holdings),
            holdings_source: "pool_mais_pagamentos".into(),
            electricity_brl_kwh: Some(0.0),
            power_w: Some(170.0),
            ..Position::default()
        }
    }

    fn run(chart: Chart, pos: &Position) -> (Indicators, Value) {
        let d = data(chart);
        let ind = indicators(&d, Spot::default(), NOW, OFFSET);
        let advice = advise(&ind, pos, &d.source, OFFSET);
        (ind, advice)
    }

    /// Forma real de 08/12/2026: 6,82 há 60 dias, pico de 13,72 há 20 dias e queda até 7,62.
    fn real_shape(ago: f64) -> f64 {
        if ago >= 20.0 {
            6.82 + (13.72 - 6.82) * (60.0 - ago.min(60.0)) / 40.0
        } else {
            7.62 + (13.72 - 7.62) * ago / 20.0
        }
    }

    #[test]
    fn indicators_basics() {
        assert_eq!(sma(&[1.0, 2.0, 3.0, 4.0], 2), Some(3.5));
        assert_eq!(sma(&[1.0], 2), None);
        let rising: Vec<f64> = (0..20).map(f64::from).collect();
        assert_eq!(rsi(&rising, 14), Some(100.0));
        let falling: Vec<f64> = (0..20).rev().map(f64::from).collect();
        assert_eq!(rsi(&falling, 14), Some(0.0));
        assert_eq!(rsi(&[1.0; 20], 14), Some(50.0));
        assert_eq!(rsi(&rising[..14], 14), None);
        let (low, mid, high) = bollinger(&[2.0; 20], 20).unwrap();
        assert_eq!((low, mid, high), (2.0, 2.0, 2.0));
        let alternating: Vec<f64> = (0..20)
            .map(|i| if i % 2 == 0 { 1.0 } else { 3.0 })
            .collect();
        let (low, mid, high) = bollinger(&alternating, 20).unwrap();
        assert_eq!((low, mid, high), (0.0, 2.0, 4.0));
        assert_eq!(day_month(NOW, OFFSET), "08/12");
        assert_eq!(day_month(0.0, 0.0), "01/01");
        assert_eq!(brl(1234.5), "R$ 1.234,50");
        assert_eq!(brl(7.62), "R$ 7,62");
        let closes = daily_closes(&[(0.0, 1.0), (3600.0, 2.0), (DAY + 1.0, 3.0)], 0.0);
        assert_eq!(closes, vec![(3600.0, 2.0), (DAY + 1.0, 3.0)]);
    }

    #[test]
    fn real_december_shape_holds_not_sell_everything() {
        let (ind, advice) = run(hourly(90, real_shape), &position(32.3));
        assert_eq!(ind.trend, "queda");
        assert!(ind.drawdown60.unwrap() < -0.4, "{:?}", ind.drawdown60);
        assert!(ind.range_position60.unwrap() < 20.0);
        assert!(ind.rsi14.unwrap() < 40.0, "{:?}", ind.rsi14);
        assert!((ind.change_24h.unwrap() - (7.62 / real_shape(1.0) - 1.0)).abs() < 1e-9);
        assert_eq!(advice["action"], "segurar", "{advice}");
        assert_eq!(advice["share_pct"], 0.0);
        let reasons = advice["reasons"].to_string();
        assert!(
            reasons.contains("abaixo do pico de 60 dias (R$ 13,72 em 18/11)"),
            "{reasons}"
        );
        assert!(reasons.contains("RSI de 14 dias"));
    }

    #[test]
    fn energy_cost_turns_hold_into_cover_energy() {
        let mut pos = position(32.3);
        pos.electricity_brl_kwh = Some(0.80);
        let (_, advice) = run(hourly(90, real_shape), &pos);
        assert_eq!(advice["action"], "cobrir_energia");
        // 170 W × 24 h = 4,08 kWh/dia × R$ 0,80 = R$ 3,264/dia; 30 dias / R$ 7,62.
        let expected = 3.264 * 30.0 / 7.62;
        assert!(
            (advice["prl"].as_f64().unwrap() - expected).abs() < 1e-6,
            "{advice}"
        );
        assert_eq!(advice["energy"]["brl_day"], 3.26);
    }

    #[test]
    fn peak_takes_profit_in_three_tranches() {
        // Subida forte e contínua: preço na máxima, acima da banda superior, RSI alto.
        let (ind, advice) = run(
            hourly(90, |ago| 5.0 + 0.002 * (90.0 - ago).powi(2)),
            &position(30.0),
        );
        assert!(ind.rsi14.unwrap() > 70.0);
        assert_eq!(ind.percentile60, Some(100.0));
        assert_eq!(advice["action"], "realizar_lucro", "{advice}");
        assert_eq!(advice["share_pct"], 50.0);
        assert_eq!(advice["confidence"], "alta");
        assert_eq!(advice["prl"], 15.0);
        let tranches = advice["tranches"].as_array().unwrap();
        assert_eq!(tranches.len(), 3);
        assert_eq!(tranches[0]["prl"], 5.0);
        assert_eq!(tranches[2]["label"], "se subir 10%");
    }

    #[test]
    fn neutral_market_sells_small_regular_part() {
        let (ind, advice) = run(
            hourly(90, |ago| {
                8.0 + 0.6 * (ago * std::f64::consts::TAU / 9.0).sin()
            }),
            &position(10.0),
        );
        assert_eq!(ind.trend, "lateral", "{ind:?}");
        assert_eq!(advice["action"], "parcela", "{advice}");
        let share = advice["share_pct"].as_f64().unwrap();
        assert!(share == 10.0 || share == 15.0);
        assert!((advice["prl"].as_f64().unwrap() - share / 10.0).abs() < 1e-9);
    }

    #[test]
    fn breaking_the_60_day_low_warns_and_protects() {
        // Lateral em 8 com mínima de 7,50 e queda nas últimas horas para 7,00.
        let (ind, advice) = run(
            hourly(90, |ago| {
                if ago < 0.5 {
                    7.0
                } else if (30.0..31.0).contains(&ago) {
                    7.5
                } else {
                    8.0
                }
            }),
            &position(10.0),
        );
        assert_eq!(ind.prior_min60.unwrap().1, 7.5);
        assert_eq!(advice["action"], "protecao", "{advice}");
        assert_eq!(advice["share_pct"], 20.0);
        assert!(
            advice["warnings"]
                .to_string()
                .contains("rompeu a mínima de 60 dias")
        );
    }

    #[test]
    fn target_price_counts_as_top_signal() {
        let mut pos = position(10.0);
        pos.target_price_brl = Some(7.9);
        let (_, advice) = run(
            hourly(90, |ago| {
                8.0 + 0.6 * (ago * std::f64::consts::TAU / 9.0).sin()
            }),
            &pos,
        );
        assert_eq!(advice["action"], "realizar_lucro", "{advice}");
        assert!(
            advice["warnings"]
                .to_string()
                .contains("Preço-alvo de R$ 7,90 atingido")
        );
    }

    #[test]
    fn missing_or_short_data_is_explicit() {
        let empty = MarketData::default();
        let ind = indicators(&empty, Spot::default(), NOW, OFFSET);
        let advice = advise(&ind, &position(10.0), "nenhuma", OFFSET);
        assert_eq!(advice["action"], "sem_dados");
        assert_eq!(advice["prl"], Value::Null);
        assert_eq!(price_json(&ind)["brl"], Value::Null);

        let (ind, advice) = run(hourly(5, |_| 8.0), &position(10.0));
        assert!(ind.daily_closes < MIN_DAILY_CLOSES);
        assert_eq!(ind.change_30d, None);
        assert_eq!(advice["action"], "parcela");
        assert_eq!(advice["confidence"], "baixa");

        let mut unknown = position(0.0);
        unknown.holdings_prl = None;
        let (_, advice) = run(hourly(90, real_shape), &unknown);
        assert_eq!(advice["prl"], Value::Null);
        assert!(
            advice["warnings"]
                .to_string()
                .contains("Saldo de PRL desconhecido")
        );
    }

    #[test]
    fn spot_newer_than_chart_becomes_current_price() {
        let d = data(hourly(90, real_shape));
        let spot = Spot {
            brl: Some(7.80),
            usd: Some(1.37),
            at: Some(NOW + 60.0),
        };
        let ind = indicators(&d, spot, NOW + 60.0, OFFSET);
        assert_eq!(ind.price_brl, Some(7.80));
        assert_eq!(ind.price_usd, Some(1.37));
        let old = Spot {
            brl: Some(99.0),
            usd: None,
            at: Some(NOW - 10.0),
        };
        assert_eq!(indicators(&d, old, NOW, OFFSET).price_brl, Some(7.62));
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hp-market-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn gecko(chart: &Chart) -> Value {
        json!({"prices": chart.prices.iter().map(|p| json!([p.0 * 1000.0, p.1])).collect::<Vec<_>>(),
               "total_volumes": chart.volumes.iter().map(|p| json!([p.0 * 1000.0, p.1])).collect::<Vec<_>>()})
    }

    #[test]
    fn coingecko_then_cache_then_history_fallback() {
        let dir = temp_dir("fallback");
        let cache = dir.join(CACHE_FILE);
        let chart = hourly(90, real_shape);
        let body = gecko(&chart);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = calls.clone();
        let online: Fetcher = Arc::new(move |_url: &str| {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(body.clone())
        });
        let no_history = || -> Result<Vec<(f64, f64, Option<f64>)>, String> {
            panic!("histórico não deveria ser lido")
        };
        let first = load_market(&online, Some(&cache), NOW, no_history);
        assert_eq!(first.source, "coingecko");
        assert_eq!(first.brl.prices.len(), chart.prices.len());
        assert!((first.brl.prices[0].0 - chart.prices[0].0).abs() < 1e-6);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        // Dentro de 30 min: cache, sem rede.
        let second = load_market(&online, Some(&cache), NOW + 600.0, no_history);
        assert_eq!(second.source, "cache");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);

        let offline: Fetcher =
            Arc::new(|_url: &str| Err("HTTP Error 429: Too Many Requests".into()));
        let stale = load_market(&offline, Some(&cache), NOW + 7200.0, no_history);
        assert_eq!(stale.source, "cache_antigo");
        assert!(stale.notes.join(" ").contains("429"));

        let history = load_market(&offline, None, NOW, || {
            Ok(vec![(NOW - 100.0, 7.5, Some(1.3)), (NOW, 7.6, None)])
        });
        assert_eq!(history.source, "historico");
        assert_eq!(history.brl.prices, vec![(NOW - 100.0, 7.5), (NOW, 7.6)]);
        assert_eq!(history.usd.prices, vec![(NOW - 100.0, 1.3)]);

        let nothing = load_market(&offline, None, NOW, || Ok(Vec::new()));
        assert_eq!(nothing.source, "nenhuma");
        let ind = indicators(&nothing, Spot::default(), NOW, OFFSET);
        assert_eq!(
            advise(&ind, &position(1.0), &nothing.source, OFFSET)["action"],
            "sem_dados"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fallback_source_lowers_confidence() {
        let mut d = data(hourly(90, |ago| 5.0 + 0.002 * (90.0 - ago).powi(2)));
        d.source = "historico".into();
        let ind = indicators(&d, Spot::default(), NOW, OFFSET);
        assert_eq!(
            advise(&ind, &position(1.0), &d.source, OFFSET)["confidence"],
            "média"
        );
    }

    #[test]
    fn text_and_prompt_carry_disclaimer_and_no_wallet() {
        let d = data(hourly(90, real_shape));
        let ind = indicators(&d, Spot::default(), NOW, OFFSET);
        let report = json!({"price": price_json(&ind), "indicators": indicators_json(&ind),
            "advice": advise(&ind, &position(32.3), "coingecko", OFFSET), "ai": {"status": "desligada"}});
        let text = render_text(&report, OFFSET);
        assert!(text.contains("PRL: R$ 7,62"), "{text}");
        assert!(text.contains("Segurar"));
        assert!(text.ends_with(DISCLAIMER));
        let prompt = ai_prompt(&report);
        assert!(!prompt.contains("holdings") && !prompt.contains("prl1"));
        assert!(prompt.contains("Segurar (não vender no fundo)"));
    }

    #[test]
    fn ai_comment_that_contradicts_the_rules_is_dropped() {
        let bad = "O preço está 47% abaixo do pico, o que o levou a recomendar a venda.";
        assert!(!ai_comment_agrees("segurar", bad));
        assert!(ai_comment_agrees(
            "segurar",
            "O preço caiu muito; esperar faz sentido."
        ));
        assert!(!ai_comment_agrees(
            "realizar_lucro",
            "Melhor segurar por enquanto."
        ));
        assert!(ai_comment_agrees(
            "realizar_lucro",
            "O RSI alto indica topo próximo."
        ));
        assert!(!ai_comment_agrees("parcela", "Vale vender tudo."));
        assert!(!ai_comment_agrees("sem_dados", "qualquer coisa"));
    }
}
