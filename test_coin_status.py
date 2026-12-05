import json
from pathlib import Path
import tempfile
import unittest

import monitor


class CoinStatusTests(unittest.TestCase):
    def test_missing_file_means_pearl_without_switcher(self):
        with tempfile.TemporaryDirectory() as folder:
            status = monitor.read_coin_status(Path(folder) / "coin-switch.json", now=100)
        self.assertEqual(status, {"active": "prl", "available": False})
        self.assertEqual(monitor.coin_description(status), "Moeda: PRL")

    def test_active_quantus_shows_megahash_and_last_switch(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "coin-switch.json"
            path.write_text(json.dumps({"active": "qtc", "updated_at": 1000,
                "last_decision": {"auto": True, "reason": "Sem candidato: QTC já é a mais rentável"},
                "history": [{"at": 900, "from": "prl", "to": "qtc", "reason": "Troca"}]}), encoding="utf-8")
            status = monitor.read_coin_status(path, now=1100)
        self.assertEqual(status["active"], "qtc")
        self.assertFalse(status["stale"])
        text = monitor.coin_description(status, 0.000359)
        self.assertIn("Moeda: QTC", text)
        self.assertIn("troca automática", text)
        self.assertIn("359.0 MH/s", text)
        self.assertIn("PRL→QTC", text)

    def test_unknown_coin_or_old_state_is_explicit(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "coin-switch.json"
            path.write_text(json.dumps({"active": "xmr", "updated_at": 0}), encoding="utf-8")
            status = monitor.read_coin_status(path, now=10_000)
            self.assertEqual(status["active"], "prl")
            self.assertTrue(status["stale"])
            self.assertIn("desatualizado", monitor.coin_description(status))
            path.write_text("[]", encoding="utf-8")
            self.assertFalse(monitor.read_coin_status(path)["available"])


if __name__ == "__main__":
    unittest.main()
