"""Cotação e recomendação de venda da PRL no painel.

O cálculo é do Rust (`hashpilot market advice --json`): indicadores, regras fixas e o
comentário opcional do Ollama local. Este módulo só acha o executável, roda a consulta numa
thread a cada 15 minutos e transforma o JSON em textos curtos. Abrir ou fechar o painel não
mexe na mineração; a consulta só lê dados e grava o cache de cotações do próprio painel.
"""
from __future__ import annotations

import datetime as dt
import json
import os
import subprocess
import threading
import time
from pathlib import Path
from typing import Any, Callable

from monitor_sensors import NO_WINDOW

INTERVAL_SECONDS = 900
RETRY_SECONDS = 300
TIMEOUT_SECONDS = 90
STALE_SECONDS = 2700
AI_MAX_CHARS = 320
CACHE_NAME = "market-chart-cache.json"
DISCLAIMER = "Não é recomendação financeira; o preço da PRL oscila muito."
SOURCE_LABELS = {
    "coingecko": "CoinGecko",
    "cache": "CoinGecko (cache de 30 min)",
    "cache_antigo": "cache antigo da CoinGecko",
    "historico": "histórico local do HashPilot",
    "nenhuma": "nenhuma fonte",
}


def cli_candidates(state_dir: Path, project_dir: Path | None = None, env: dict[str, str] | None = None) -> list[Path]:
    """Executáveis `hashpilot.exe` possíveis, mais novo primeiro.

    O serviço do rig grava o caminho do executável que o serve em `rig-rust-exe.txt`. O
    `Atualizar-Rig.ps1` compila em `rust/target/atualizacao` antes da troca; esse arquivo
    não fica em uso e já traz os subcomandos novos."""
    env = os.environ if env is None else env
    found: list[Path] = []
    if env.get("HASHPILOT_CLI"):
        found.append(Path(env["HASHPILOT_CLI"]))
    try:
        service = Path((Path(state_dir) / "rig-rust-exe.txt").read_text(encoding="utf-8-sig").strip())
    except (OSError, ValueError):
        service = None
    roots = []
    if service is not None and service.name.lower() == "hashpilot.exe":
        found.append(service)
        roots.append(service.parent.parent)
    project = Path(project_dir) if project_dir is not None else Path(__file__).resolve().parent
    roots.append(project / "rust" / "target")
    for root in roots:
        found += [root / "atualizacao" / "release" / "hashpilot.exe", root / "release" / "hashpilot.exe"]
    unique: list[Path] = []
    for path in found:
        if path not in unique and path.is_file():
            unique.append(path)
    forced = unique[:1] if env.get("HASHPILOT_CLI") and unique and unique[0] == Path(env["HASHPILOT_CLI"]) else []
    rest = sorted((p for p in unique if p not in forced), key=lambda p: p.stat().st_mtime, reverse=True)
    return forced + rest


class Unsupported(RuntimeError):
    """O executável é anterior ao `market advice`."""


def run_cli(executable: Path, state_dir: Path, ai: bool = True) -> dict[str, Any]:
    arguments = [str(executable), "market", "advice", "--json", "--state-dir", str(state_dir),
                 "--cache", str(Path(state_dir) / CACHE_NAME)]
    if ai:
        arguments.append("--ai")
    result = subprocess.run(arguments, capture_output=True, timeout=TIMEOUT_SECONDS,
                            creationflags=NO_WINDOW, encoding="utf-8", errors="replace")
    if result.returncode == 2 and "comando desconhecido" in (result.stderr or ""):
        raise Unsupported(str(executable))
    if result.returncode != 0:
        stderr = (result.stderr or "").strip()
        raise RuntimeError(stderr.splitlines()[-1] if stderr else f"código {result.returncode}")
    report = json.loads(result.stdout)
    if not isinstance(report, dict):
        raise ValueError("Resposta do market advice precisa ser um objeto JSON")
    return report


def fetch_report(state_dir: Path, candidates: Callable[[], list[Path]] | None = None,
                 runner: Callable[[Path, Path], dict[str, Any]] | None = None) -> dict[str, Any]:
    """Primeiro executável que conhece `market advice`."""
    candidates = candidates or (lambda: cli_candidates(state_dir))
    runner = runner or run_cli
    paths = candidates()
    if not paths:
        raise FileNotFoundError("hashpilot.exe não encontrado (o serviço em Rust nunca foi compilado aqui)")
    for path in paths:
        try:
            report = runner(path, state_dir)
        except Unsupported:
            continue
        report["_executable"] = str(path)
        return report
    raise Unsupported("O hashpilot.exe instalado é anterior à recomendação de venda; atualize o serviço")


class MarketAdvisor:
    """Consulta em segundo plano; `poll()` nunca bloqueia a interface."""

    def __init__(self, state_dir: Path, fetch: Callable[[], dict[str, Any]] | None = None,
                 clock: Callable[[], float] = time.time):
        self.state_dir = Path(state_dir)
        self._fetch = fetch or (lambda: fetch_report(self.state_dir))
        self._clock = clock
        self._lock = threading.Lock()
        self._thread: threading.Thread | None = None
        self._next_at = 0.0
        self.report: dict[str, Any] | None = None
        self.error: str | None = None
        self.updated_at: float | None = None

    def _work(self) -> None:
        try:
            report = self._fetch()
        except Exception as error:  # noqa: BLE001 - o painel mostra o erro; nada para.
            with self._lock:
                self.error = str(error) or type(error).__name__
                self._next_at = self._clock() + RETRY_SECONDS
            return
        with self._lock:
            self.report, self.error, self.updated_at = report, None, self._clock()
            self._next_at = self.updated_at + INTERVAL_SECONDS

    def poll(self, wait: bool = False) -> dict[str, Any]:
        with self._lock:
            running = self._thread is not None and self._thread.is_alive()
            if not running and self._clock() >= self._next_at:
                self._next_at = self._clock() + TIMEOUT_SECONDS + 10
                self._thread = threading.Thread(target=self._work, name="market-advice", daemon=True)
                self._thread.start()
            thread = self._thread
        if wait and thread is not None:
            thread.join(TIMEOUT_SECONDS + 5)
        with self._lock:
            return {"report": self.report, "error": self.error, "updated_at": self.updated_at}


def _number(value: Any) -> float | None:
    return float(value) if isinstance(value, (int, float)) and not isinstance(value, bool) and value == value else None


def _brl(value: Any) -> str:
    number = _number(value)
    if number is None:
        return "N/D"
    text = f"{abs(number):,.2f}".replace(",", "_").replace(".", ",").replace("_", ".")
    return ("-" if number < 0 else "") + "R$ " + text


def _dec(value: float, places: int) -> str:
    return f"{value:.{places}f}".replace(".", ",")


def _change(value: Any) -> str:
    number = _number(value)
    if number is None:
        return "N/D"
    return ("+" if number > 0 else "") + f"{number:.1f}%".replace(".", ",")


def _moment(value: Any) -> str:
    number = _number(value)
    return dt.datetime.fromtimestamp(number).strftime("%d/%m %H:%M") if number else "N/D"


def describe(state: dict[str, Any], now: float | None = None) -> dict[str, str]:
    """Textos do painel a partir do estado do `MarketAdvisor`. Dado ausente é dito como tal."""
    now = time.time() if now is None else now
    report = state.get("report")
    error = state.get("error")
    if not isinstance(report, dict):
        waiting = "Venda de PRL: " + (f"indisponível · {error}" if error else "consultando…")
        return {"changes": "Variação: aguardando", "headline": waiting, "amount": "", "reasons": "",
                "ai": "", "footer": DISCLAIMER, "summary": "indisponível" if error else "consultando…",
                "price": "N/D"}
    price = report.get("price") or {}
    advice = report.get("advice") or {}
    source = report.get("source") or {}
    generated = _number(report.get("generated_at"))
    stale = generated is None or now - generated > STALE_SECONDS
    changes = (f"Variação PRL/BRL: 24 h {_change(price.get('change_24h_pct'))} · 7 d {_change(price.get('change_7d_pct'))}"
               f" · 30 d {_change(price.get('change_30d_pct'))}   |   US$: 24 h {_change(price.get('usd_change_24h_pct'))}"
               f" · 7 d {_change(price.get('usd_change_7d_pct'))} · 30 d {_change(price.get('usd_change_30d_pct'))}")
    label = str(advice.get("label") or "Sem recomendação")
    confidence = str(advice.get("confidence") or "N/D")
    headline = f"Venda de PRL: {label} · confiança {confidence}" + (" · desatualizado" if stale else "")
    prl, holdings = _number(advice.get("prl")), _number(advice.get("holdings_prl"))
    base = ("sell_strategy.holdings_prl" if advice.get("holdings_source") == "configurado"
            else "pool + pagamentos recebidos; vendas fora do HashPilot não aparecem")
    usd = _number(advice.get("usd"))
    if prl is not None and prl > 0:
        amount = f"Sugestão: vender {_dec(prl, 4)} PRL ≈ {_brl(advice.get('brl'))}"
        if usd is not None:
            amount += f" / US$ {_dec(usd, 2)}"
        if holdings is not None:
            amount += f" · {_dec(_number(advice.get('share_pct')) or 0, 0)}% de {_dec(holdings, 4)} PRL ({base})"
        tranches = [t for t in advice.get("tranches") or [] if isinstance(t, dict)]
        if tranches:
            amount += "\nParcelas: " + " · ".join(
                f"{t.get('label')}: {_dec(_number(t.get('prl')) or 0, 4)} PRL a {_brl(t.get('price_brl'))}" for t in tranches)
    elif holdings is not None:
        amount = f"Sugestão: não vender agora · base conhecida {_dec(holdings, 4)} PRL ({base})"
    else:
        amount = "Saldo de PRL desconhecido: quantidade não calculada"
    reasons = "  •  ".join(item for item in advice.get("reasons") or [] if isinstance(item, str))
    lines = ([f"• {reasons}"] if reasons else []) + [f"⚠ {item}" for item in advice.get("warnings") or [] if isinstance(item, str)]
    ai = report.get("ai") or {}
    if ai.get("status") == "ok" and ai.get("comment"):
        comment = str(ai["comment"]).strip()
        comment = comment if len(comment) <= AI_MAX_CHARS else comment[:AI_MAX_CHARS].rsplit(" ", 1)[0] + "…"
        ai_text = f"Comentário da IA (Ollama local · {ai.get('model')}; não altera a recomendação): {comment}"
    elif ai.get("reason"):
        ai_text = f"IA: {ai['reason']}"
    else:
        ai_text = ""
    footer = (f"Fonte: {SOURCE_LABELS.get(source.get('kind'), source.get('kind') or 'N/D')} · cotação {_moment(price.get('at'))}"
              f" · calculado {_moment(generated)}" + (" · desatualizado" if stale else "") + " · regras fixas (MM7/MM30, RSI14, Bollinger 20 d, faixa de 60 d). "
              + DISCLAIMER)
    notes = [str(note) for note in source.get("notes") or []]
    if error:
        notes.append(f"Última consulta falhou: {error}")
    if notes:
        footer += "\n" + " · ".join(notes)
    summary = label + (" · desatualizado" if stale else "")
    return {"changes": changes, "headline": headline, "amount": amount, "reasons": "\n".join(lines),
            "ai": ai_text, "footer": footer, "summary": summary, "price": _brl(price.get("brl"))}
