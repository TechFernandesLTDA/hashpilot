//! `hashpilot market advice`: cotação da Pearl em BRL e USD e recomendação de venda.
//!
//! Lê o `settings.json`, o `finance-cache.json`, o `latest.json` e, como reserva, o
//! `history.sqlite3` (somente leitura). Consulta a CoinGecko pública. O único arquivo que pode
//! gravar é o cache de cotações indicado em `--cache` (o painel passa o seu); sem `--cache`,
//! nada é gravado. A IA (só Ollama local, com `--ai`) apenas comenta a recomendação pronta.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hashpilot_finance::market::{self, Position, Spot};
use serde_json::{Value, json};

use crate::{Failure, Options, read_json, state_dir};

pub enum Output {
    Text(String),
    Json(Value),
}

const AI_SYSTEM: &str = "Você é um analista de mercado cauteloso. Responda só com um parágrafo curto em \
português do Brasil. Não recomende ação diferente da informada e não invente números.";

fn finite(value: &Value) -> Option<f64> {
    value.as_f64().filter(|x| x.is_finite())
}

/// Offset do fuso local em segundos (datas `dd/mm` e dias de fechamento).
fn local_offset() -> f64 {
    f64::from(chrono::Local::now().offset().local_minus_utc())
}

pub fn command(arguments: &[String]) -> Result<Output, Failure> {
    let Some((action, rest)) = arguments.split_first() else {
        return Err(Failure::Usage("market exige uma ação: advice".into()));
    };
    if action != "advice" {
        return Err(Failure::Usage(format!(
            "ação desconhecida: market {action}"
        )));
    }
    let options = Options::parse(
        rest,
        &["state-dir", "cache", "now", "replay"],
        &["json", "ai", "offline"],
    )?;
    let state = match options.text("state-dir") {
        Some(path) => PathBuf::from(path),
        None => state_dir().map_err(Failure::Runtime)?,
    };
    let now = options
        .number("now")?
        .unwrap_or_else(crate::nvidia::now_epoch);
    let fetcher: hashpilot_finance::Fetcher = if options.flag("offline") {
        Arc::new(|_url: &str| Err("modo offline".to_string()))
    } else if let Some(path) = options.text("replay") {
        let responses = read_json(Path::new(path))?;
        Arc::new(move |url: &str| {
            responses
                .get(url)
                .cloned()
                .ok_or_else(|| format!("sem resposta gravada para {url}"))
        })
    } else {
        hashpilot_finance::network_fetcher()
    };
    let cache = options.text("cache").map(PathBuf::from);
    let report = build_report(&state, &fetcher, cache.as_deref(), now, options.flag("ai"))?;
    if options.flag("json") {
        Ok(Output::Json(report))
    } else {
        Ok(Output::Text(market::render_text(&report, local_offset())))
    }
}

pub fn build_report(
    state: &Path,
    fetcher: &hashpilot_finance::Fetcher,
    cache: Option<&Path>,
    now: f64,
    with_ai: bool,
) -> Result<Value, Failure> {
    let offset = local_offset();
    let settings = hashpilot_core::config::load_settings(&state.join("settings.json"))
        .map_err(Failure::Runtime)?;
    let settings = Value::Object(settings);
    let wallet = crate::history::settings_wallet(state).map_err(Failure::Runtime)?;

    // Saldo, cotação de 60 s e ritmo de mineração, do mesmo modelo que o painel usa.
    let latest = read_json(&state.join("latest.json")).unwrap_or(Value::Null);
    let fresh_latest = finite(&latest["collected_at"]).is_some_and(|at| (now - at).abs() < 300.0);
    let totals = &latest["rig"]["totals"];
    let hashrate = finite(&totals["hashrate_ths"]).filter(|_| fresh_latest);
    let power_w = finite(&totals["power_w"]).filter(|_| fresh_latest);
    let cache_file = state.join(hashpilot_finance::collector::CACHE_FILE);
    let model = read_json(&cache_file).ok().map(|finance| {
        hashpilot_finance::financial_model(&finance, hashrate, now, &wallet, &settings)
    });
    let model = model.unwrap_or(Value::Null);
    let spot = Spot {
        brl: finite(&model["price_brl"]),
        usd: finite(&model["price_usd"]),
        at: finite(&model["price_at"]),
    };

    let strategy = &settings["sell_strategy"];
    let configured = finite(&strategy["holdings_prl"]).filter(|x| *x >= 0.0);
    let position = Position {
        holdings_prl: configured.or_else(|| finite(&model["accumulated_prl"])),
        holdings_source: if configured.is_some() {
            "configurado"
        } else {
            "pool_mais_pagamentos"
        }
        .into(),
        pool_prl: finite(&model["unpaid_prl"]),
        prl_per_day: finite(&model["forecast"]["prl_day"]),
        target_price_brl: finite(&strategy["target_price_brl"]).filter(|x| *x > 0.0),
        electricity_brl_kwh: finite(&settings["electricity_price_brl_kwh"]).filter(|x| *x >= 0.0),
        power_w,
    };

    let database = state.join("history.sqlite3");
    let data = market::load_market(fetcher, cache, now, || {
        hashpilot_history::HistoryReader::open(&database)
            .map_err(|error| error.to_string())?
            .price_points(&wallet, now - 90.0 * 86400.0)
    });
    let indicators = market::indicators(&data, spot, now, offset);
    let advice = market::advise(&indicators, &position, &data.source, offset);
    let mut report = json!({
        "generated_at": now,
        "source": {"kind": data.source, "fetched_at": data.fetched_at, "notes": data.notes,
                   "spot_from_finance_cache": spot.at.is_some()},
        "price": market::price_json(&indicators),
        "indicators": market::indicators_json(&indicators),
        "advice": advice,
        "ai": {"status": "desligada"},
        "disclaimer": market::DISCLAIMER,
    });
    if with_ai {
        report["ai"] = ai_comment(&settings, &report);
    }
    Ok(report)
}

/// Comentário da IA, só com Ollama local e com a IA ligada nas configurações.
fn ai_comment(settings: &Value, report: &Value) -> Value {
    use hashpilot_rig::ai_advisor::{OllamaAdvisor, configuration};
    if report["advice"]["action"] == "sem_dados" {
        return json!({"status": "indisponivel", "reason": "Sem dados de preço para comentar."});
    }
    let config = match configuration(settings) {
        Ok(config) => config,
        Err(error) => return json!({"status": "indisponivel", "reason": error.describe()}),
    };
    if config["enabled"] != Value::Bool(true) {
        return json!({"status": "desligada", "reason": "IA desligada nas configurações."});
    }
    if config["provider"] != "ollama" {
        return json!({"status": "indisponivel",
            "reason": "O comentário de mercado usa só o Ollama local; nenhum dado vai para a nuvem."});
    }
    let model = config["model"].clone();
    let result = OllamaAdvisor::new(&model, "http://127.0.0.1:11434", &json!(30))
        .and_then(|advisor| advisor.comment(AI_SYSTEM, &market::ai_prompt(report)));
    match result {
        Ok(text)
            if market::ai_comment_agrees(
                report["advice"]["action"].as_str().unwrap_or(""),
                &text,
            ) =>
        {
            json!({"status": "ok", "provider": "ollama", "model": model, "comment": text})
        }
        Ok(_) => json!({"status": "descartado", "provider": "ollama", "model": model,
            "reason": "O comentário da IA contradizia a recomendação calculada e foi descartado."}),
        Err(error) => json!({"status": "erro", "provider": "ollama", "model": model,
                             "reason": error.describe()}),
    }
}
