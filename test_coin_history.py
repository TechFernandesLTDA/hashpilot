"""Histórico por moeda: a linha da Quantus é marcada e não entra nas médias de TH/s da Pearl."""
import datetime as dt
from pathlib import Path
import tempfile
import time
import unittest

from gpu_telemetry import parse_gpu_log
from history import HistoryStore
from miner_log import pearl_hashrate

# Trechos reais do log da RTX 3070 em 05/12/2026 (SRBMiner 3.9.3), com carimbos de hoje.
QUANTUS = """[{d} 19:58:04] Miner version: 3.9.3
[{d} 19:58:04] Algorithm/s: quantus [2.00% fee]
[{d} 20:20:04] Uptime: 0d 00:22:01
[{d} 20:20:04] [A0][quantus]
[{d} 20:20:04] GPU0 RTX 3070: 339.86 MH/s [T:75C FAN:92% P:163.5W EFF:2.079 CC:1620 VDDC:838 MC:5001 A:26 R:0 HW:0]
[{d} 20:20:04] Total: 339.86 MH/s [P:163.5W EFF:2.079 A:26 R:0 HW:0]
"""
PEARL = """[{d} 19:14:21] Algorithm/s: pearlhash [2.00% fee]
[{d} 19:14:52] [A0][pearlhash]
[{d} 19:14:52] GPU0 RTX 3070: 76.08 TH/s [T:73C FAN:83% P:151.6W EFF:0.502 CC:1650 VDDC:850 MC:5001 A:0 R:0 HW:0]
"""


def stamp(text):
    return dt.datetime.strptime(text, "%Y-%m-%d %H:%M:%S").timestamp()


class AlgorithmParseTests(unittest.TestCase):
    def setUp(self):
        self.day = dt.date.today().isoformat()
        self.now = stamp(self.day + " 23:00:00")

    def test_quantus_rate_is_tagged(self):
        miner = parse_gpu_log(QUANTUS.format(d=self.day), "GPU-x", 0, self.now)
        self.assertEqual(miner["algorithm"], "quantus")
        self.assertAlmostEqual(miner["hashrate"], 339.86e-6)
        self.assertIsNone(pearl_hashrate(miner))

    def test_status_header_survives_a_tail_without_the_start(self):
        # Horas depois, o fim do log lido não tem mais "Algorithm/s:", só o cabeçalho do bloco.
        tail = "\n".join(QUANTUS.format(d=self.day).splitlines()[3:])
        self.assertEqual(parse_gpu_log(tail, "GPU-x", 0, self.now)["algorithm"], "quantus")

    def test_pearl_rate_is_kept(self):
        miner = parse_gpu_log(PEARL.format(d=self.day), "GPU-x", 0, self.now)
        self.assertEqual(miner["algorithm"], "pearlhash")
        self.assertEqual(pearl_hashrate(miner), 76.08)

    def test_new_miner_process_forgets_the_old_algorithm(self):
        text = PEARL.format(d=self.day) + f"[{self.day} 21:00:00] Miner version: 3.9.5\n"
        self.assertNotIn("algorithm", parse_gpu_log(text, "GPU-x", 0, self.now))

    def test_untagged_rows(self):
        self.assertEqual(pearl_hashrate({"hashrate": 78.5}), 78.5)
        self.assertEqual(pearl_hashrate({"hashrate": 0.0}), 0.0)
        # 05/12/2026 19:58–21:01: Quantus gravada sem marca como 0,00034 TH/s.
        self.assertIsNone(pearl_hashrate({"hashrate": 0.00033577}))
        self.assertIsNone(pearl_hashrate({"hashrate": None}))


class RestoreIgnoresOtherCoinTests(unittest.TestCase):
    def test_restore_gpu_keeps_only_pearl_points(self):
        with tempfile.TemporaryDirectory() as folder:
            store = HistoryStore(Path(folder) / "history.sqlite3", "wallet")
            try:
                now = time.time() - 100
                rows = [(now, {"hashrate": 78.5, "hashrate_at": now, "algorithm": "pearlhash"}),
                        (now + 10, {"hashrate": 0.000341, "hashrate_at": now + 10, "algorithm": "quantus"}),
                        (now + 20, {"hashrate": 0.000336, "hashrate_at": now + 20}),
                        (now + 30, {"hashrate": 78.1, "hashrate_at": now + 30})]
                for at, miner in rows:
                    store.rig_telemetry({"devices": [{"uuid": "GPU-a", "wallet": "wallet", "collected_at": at,
                                                      "gpu": {"temperature.gpu": 74}, "miner": miner}]})
                self.assertTrue(store.flush())
                points = store.restore_gpu("GPU-a", now - 1, "wallet")["points"]
                self.assertEqual([rate for _, rate in points["hash"]], [78.5, 78.1])
                # Os sensores da linha da Quantus continuam no gráfico.
                self.assertEqual(len(points["temp"]), 4)
            finally:
                store.close()


if __name__ == "__main__":
    unittest.main()
