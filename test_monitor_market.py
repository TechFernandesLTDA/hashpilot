import json
import os
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import monitor_market
from monitor_market import MarketAdvisor, Unsupported, cli_candidates, describe, fetch_report, run_cli

NOW = 1_796_760_000.0

HOLD = {
    "generated_at": NOW,
    "source": {"kind": "coingecko", "fetched_at": NOW, "notes": []},
    "price": {"brl": 7.62, "usd": 1.34, "at": NOW, "change_24h_pct": -7.45, "change_7d_pct": -19.4,
              "change_30d_pct": -19.37, "usd_change_24h_pct": -8.2, "usd_change_7d_pct": None, "usd_change_30d_pct": -23.0},
    "advice": {"action": "segurar", "label": "Segurar (não vender no fundo)", "share_pct": 0.0, "prl": 0.0,
               "brl": 0.0, "usd": 0.0, "confidence": "média",
               "reasons": ["Preço 44,5% abaixo do pico de 60 dias (R$ 13,72 em 18/11).", "RSI de 14 dias: 31."],
               "warnings": [], "tranches": [], "holdings_prl": 32.3, "holdings_source": "pool_mais_pagamentos"},
    "ai": {"status": "ok", "provider": "ollama", "model": "qwen2.5:0.5b", "comment": "Esperar faz sentido."},
}


class DescribeTests(unittest.TestCase):
    def test_hold_shows_price_changes_reasons_and_disclaimer(self):
        texts = describe({"report": HOLD, "error": None}, now=NOW + 60)
        self.assertEqual(texts["headline"], "Venda de PRL: Segurar (não vender no fundo) · confiança média")
        self.assertIn("24 h -7,5%", texts["changes"])
        self.assertIn("7 d -19,4%", texts["changes"])
        self.assertIn("US$: 24 h -8,2% · 7 d N/D", texts["changes"])
        self.assertIn("não vender agora · base conhecida 32,3000 PRL (pool + pagamentos", texts["amount"])
        self.assertIn("(R$ 13,72 em 18/11).  •  RSI de 14 dias: 31.", texts["reasons"])
        self.assertIn("não altera a recomendação", texts["ai"])
        long = json.loads(json.dumps(HOLD))
        long["ai"]["comment"] = "palavra " * 100
        self.assertLessEqual(len(describe({"report": long}, now=NOW)["ai"]), monitor_market.AI_MAX_CHARS + 90)
        self.assertIn("Fonte: CoinGecko", texts["footer"])
        self.assertIn(monitor_market.DISCLAIMER, texts["footer"])
        self.assertNotIn("desatualizado", texts["footer"])
        self.assertEqual(texts["price"], "R$ 7,62")
        self.assertEqual(texts["summary"], "Segurar (não vender no fundo)")

    def test_take_profit_lists_amount_and_tranches(self):
        report = json.loads(json.dumps(HOLD))
        report["advice"].update({"action": "realizar_lucro", "label": "Realizar lucro: vender 50% em 3 parcelas",
                                 "share_pct": 50.0, "prl": 15.0, "brl": 300.0, "usd": 52.5, "holdings_prl": 30.0,
                                 "warnings": ["Preço-alvo de R$ 20,00 atingido."],
                                 "tranches": [{"label": "agora", "prl": 5.0, "price_brl": 20.0},
                                              {"label": "se subir 5%", "prl": 5.0, "price_brl": 21.0}]})
        texts = describe({"report": report}, now=NOW)
        self.assertIn("vender 15,0000 PRL ≈ R$ 300,00 / US$ 52,50 · 50% de 30,0000 PRL", texts["amount"])
        self.assertIn("Parcelas: agora: 5,0000 PRL a R$ 20,00 · se subir 5%: 5,0000 PRL a R$ 21,00", texts["amount"])
        self.assertIn("⚠ Preço-alvo de R$ 20,00 atingido.", texts["reasons"])

    def test_missing_report_error_and_stale_are_explicit(self):
        waiting = describe({})
        self.assertIn("consultando", waiting["headline"])
        self.assertEqual(waiting["price"], "N/D")
        failed = describe({"report": None, "error": "hashpilot.exe não encontrado"})
        self.assertIn("indisponível · hashpilot.exe não encontrado", failed["headline"])
        stale = describe({"report": HOLD, "error": "HTTP 429"}, now=NOW + 4 * 3600)
        self.assertIn("desatualizado", stale["footer"])
        self.assertIn("Última consulta falhou: HTTP 429", stale["footer"])
        unknown = json.loads(json.dumps(HOLD))
        unknown["advice"].update({"prl": None, "holdings_prl": None})
        unknown["price"]["change_24h_pct"] = None
        texts = describe({"report": unknown}, now=NOW)
        self.assertIn("Saldo de PRL desconhecido", texts["amount"])
        self.assertIn("24 h N/D", texts["changes"])


class CliTests(unittest.TestCase):
    def test_candidates_prefer_newest_and_follow_service_exe(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            service = root / "repo/rust/target/release/hashpilot.exe"
            staged = root / "repo/rust/target/atualizacao/release/hashpilot.exe"
            for index, path in enumerate((service, staged)):
                path.parent.mkdir(parents=True)
                path.write_text("exe", encoding="ascii")
                os.utime(path, (1000 + index, 1000 + index))
            state = root / "state"
            state.mkdir()
            (state / "rig-rust-exe.txt").write_text(str(service), encoding="utf-8")
            self.assertEqual(cli_candidates(state, project_dir=root / "outro", env={}), [staged, service])
            forced = root / "forced.exe"
            forced.write_text("exe", encoding="ascii")
            self.assertEqual(cli_candidates(state, project_dir=root / "outro", env={"HASHPILOT_CLI": str(forced)})[0], forced)
            self.assertEqual(cli_candidates(root / "vazio", project_dir=root / "outro", env={}), [])

    def test_fetch_skips_old_executables_and_reports_absence(self):
        old, new = Path("old.exe"), Path("new.exe")

        def runner(path, state):
            if path == old:
                raise Unsupported(str(path))
            return {"advice": {"action": "segurar"}}

        report = fetch_report(Path("."), candidates=lambda: [old, new], runner=runner)
        self.assertEqual(report["_executable"], "new.exe")
        with self.assertRaises(Unsupported):
            fetch_report(Path("."), candidates=lambda: [old], runner=runner)
        with self.assertRaises(FileNotFoundError):
            fetch_report(Path("."), candidates=lambda: [], runner=runner)

    def test_run_cli_arguments_and_unknown_command(self):
        calls = []

        def fake(arguments, **kwargs):
            calls.append(arguments)
            return subprocess.CompletedProcess(arguments, 0, stdout=json.dumps(HOLD), stderr="")

        with patch.object(monitor_market.subprocess, "run", side_effect=fake):
            self.assertEqual(run_cli(Path("h.exe"), Path("S"))["advice"]["action"], "segurar")
        self.assertEqual(calls[0][:4], ["h.exe", "market", "advice", "--json"])
        self.assertIn("--ai", calls[0])
        self.assertIn(str(Path("S") / "market-chart-cache.json"), calls[0])
        unknown = subprocess.CompletedProcess([], 2, stdout="", stderr="erro: comando desconhecido: market\n")
        with patch.object(monitor_market.subprocess, "run", return_value=unknown):
            with self.assertRaises(Unsupported):
                run_cli(Path("h.exe"), Path("S"))
        broken = subprocess.CompletedProcess([], 1, stdout="", stderr="linha\nerro: settings ilegível\n")
        with patch.object(monitor_market.subprocess, "run", return_value=broken):
            with self.assertRaisesRegex(RuntimeError, "settings ilegível"):
                run_cli(Path("h.exe"), Path("S"))


class AdvisorTests(unittest.TestCase):
    def test_poll_runs_in_background_caches_and_retries(self):
        clock = [NOW]
        results = [RuntimeError("CoinGecko fora"), HOLD]
        calls = []

        def fetch():
            calls.append(clock[0])
            item = results.pop(0)
            if isinstance(item, Exception):
                raise item
            return item

        advisor = MarketAdvisor(Path("."), fetch=fetch, clock=lambda: clock[0])
        state = advisor.poll(wait=True)
        self.assertEqual(state["error"], "CoinGecko fora")
        self.assertIsNone(state["report"])
        advisor.poll(wait=True)
        self.assertEqual(len(calls), 1, "não repete antes do intervalo de nova tentativa")
        clock[0] += monitor_market.RETRY_SECONDS + 1
        state = advisor.poll(wait=True)
        self.assertEqual(state["report"], HOLD)
        self.assertIsNone(state["error"])
        clock[0] += 60
        advisor.poll(wait=True)
        self.assertEqual(len(calls), 2, "resultado reaproveitado por 15 min")
        clock[0] += monitor_market.INTERVAL_SECONDS
        results.append(HOLD)
        advisor.poll(wait=True)
        self.assertEqual(len(calls), 3)

    def test_poll_does_not_block(self):
        started = time.monotonic()

        def slow():
            time.sleep(0.3)
            return HOLD

        advisor = MarketAdvisor(Path("."), fetch=slow)
        self.assertIsNone(advisor.poll()["report"])
        self.assertLess(time.monotonic() - started, 0.2)
        self.assertEqual(advisor.poll(wait=True)["report"], HOLD)


if __name__ == "__main__":
    unittest.main()
