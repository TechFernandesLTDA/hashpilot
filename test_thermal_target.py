import json
from pathlib import Path
import tempfile
import unittest
from thermal_target import MEMORY_SETTLE_S, MemoryExplorer, TargetTemperatureController, clamp_target
from gpu_agent import read_fan, read_target_temperature


class ClampTests(unittest.TestCase):
    def test_target_is_bounded_below_hard_limit(self):
        self.assertEqual(clamp_target(90, 83), 80)
        self.assertEqual(clamp_target(30, 83), 50)
        self.assertEqual(clamp_target("72", 83), 72)
        self.assertIsNone(clamp_target(None, 83))
        self.assertIsNone(clamp_target("abc", 83))
        self.assertIsNone(clamp_target(float("nan"), 83))


class PolicyTests(unittest.TestCase):
    def setUp(self):
        self.c = TargetTemperatureController(72)

    def test_above_target_with_saturated_fan_reduces(self):
        self.assertEqual(self.c.step(73.5, 100, 1650, 0).action, "clock_down")

    def test_above_target_with_fan_headroom_holds(self):
        self.assertEqual(self.c.step(73.5, 60, 1650, 0).action, "hold")

    def test_far_above_target_reduces_even_without_saturated_fan(self):
        self.assertEqual(self.c.step(74.5, 60, 1650, 0).action, "clock_down")

    def test_down_steps_respect_interval(self):
        self.assertEqual(self.c.step(73.5, 100, 1650, 0).action, "clock_down")
        self.c.notify_applied("clock_down", 1650, 1635, 0)
        self.assertEqual(self.c.step(73.5, 100, 1635, 2).action, "hold")
        self.assertEqual(self.c.step(73.5, 100, 1635, 6).action, "clock_down")

    def test_deadband_holds(self):
        for temp in (70.5, 71, 72, 72.5):
            self.assertEqual(self.c.step(temp, 100, 1650, 0).action, "hold", temp)

    def test_sustained_headroom_raises(self):
        self.assertEqual(self.c.step(68, 80, 1650, 0).action, "hold")
        self.assertEqual(self.c.step(68, 80, 1650, 10).action, "hold")
        self.assertEqual(self.c.step(68, 80, 1650, 20).action, "clock_up")

    def test_overshoot_after_raise_learns_ceiling(self):
        self.c.step(68, 80, 1650, 0)
        self.assertEqual(self.c.step(68, 80, 1650, 20).action, "clock_up")
        self.c.notify_applied("clock_up", 1650, 1665, 20)
        self.assertEqual(self.c.step(73.5, 100, 1665, 40).action, "clock_down")
        self.assertEqual(self.c.ceiling_mhz, 1650)
        self.c.notify_applied("clock_down", 1665, 1650, 40)
        # Esfriou de novo: nÃ£o volta a subir acima do teto aprendido.
        for t in range(42, 200, 2):
            self.assertEqual(self.c.step(68, 80, 1650, t).action, "hold")

    def test_ceiling_expires(self):
        self.c._learn_ceiling(1650, 0)
        self.c.step(68, 80, 1650, 601)
        self.assertEqual(self.c.step(68, 80, 1650, 640).action, "clock_up")

    def test_raise_without_hashrate_gain_steps_back(self):
        self.c.record_hashrate(1650, 75.0)
        self.c.step(68, 80, 1650, 0, hashrate=75.0)
        self.assertEqual(self.c.step(68, 80, 1650, 20, hashrate=75.0).action, "clock_up")
        self.c.notify_applied("clock_up", 1650, 1665, 20, rate_before=75.0)
        for t in range(22, 64, 2):
            self.c.step(68, 80, 1665, t, hashrate=75.05)
        self.assertEqual(self.c.step(68, 80, 1665, 66, hashrate=75.05).action, "clock_down")
        self.assertEqual(self.c.ceiling_mhz, 1650)

    def test_raise_with_gain_keeps_climbing(self):
        self.c.step(68, 80, 1650, 0, hashrate=75.0)
        self.c.step(68, 80, 1650, 20, hashrate=75.0)
        self.c.notify_applied("clock_up", 1650, 1665, 20, rate_before=75.0)
        for t in range(22, 66, 2):
            self.c.step(68, 80, 1665, t, hashrate=76.0)
        self.assertIsNone(self.c.ceiling_mhz)
        self.assertEqual(self.c.step(68, 80, 1665, 90, hashrate=76.0).action, "clock_up")

    def test_missing_sensor_holds(self):
        self.assertEqual(self.c.step(None, 100, 1650, 0).action, "hold")


class SettingsTests(unittest.TestCase):
    def test_per_gpu_override_wins_over_global(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "settings.json"
            path.write_text(json.dumps({"target_temperature_c": 70, "gpu_settings": {"GPU-a": {"target_temperature_c": 68}}}), encoding="utf-8")
            self.assertEqual(read_target_temperature(path, "GPU-a"), 68)
            self.assertEqual(read_target_temperature(path, "GPU-b"), 70)
            path.write_text("{}", encoding="utf-8")
            self.assertIsNone(read_target_temperature(path, "GPU-a"))
            path.write_text("  ", encoding="utf-8")
            self.assertIsNone(read_target_temperature(path, "GPU-a"))

    def test_fan_reading_is_tolerant(self):
        gpu = {"uuid": "GPU-a"}
        self.assertEqual(read_fan(gpu, command=lambda a: "93\n"), 93)
        self.assertIsNone(read_fan(gpu, command=lambda a: "[N/A]\n"))
        def broken(a): raise RuntimeError("smi")
        self.assertIsNone(read_fan(gpu, command=broken))


if __name__ == "__main__":
    unittest.main()


class MemoryExplorerTests(unittest.TestCase):
    def run_round(self, explorer, rates, start=0.0, temp=75, errors=0):
        """Simula amostras a cada 2 s; rates: clock -> hashrate medido naquele clock."""
        applied=[];now=start
        for _ in range(2000):
            wanted=explorer.step(now,temp,rates.get(explorer.current_mhz),errors)
            if wanted is not None:applied.append(wanted)
            if not explorer.queue and explorer.best_mhz is not None and explorer.current_mhz==explorer.best_mhz and applied:
                break
            now+=2
        return applied,now

    def test_picks_memory_with_highest_hashrate(self):
        e=MemoryExplorer([6801,5001,405],78)
        applied,_=self.run_round(e,{6801:75.7,5001:80.1,405:79.0})
        self.assertEqual(e.best_mhz,5001)
        self.assertEqual(applied[-1],5001)
        self.assertEqual(set(e.scores),{6801.0,5001.0,405.0})

    def test_hot_or_erroring_candidate_is_disqualified(self):
        e=MemoryExplorer([6801,5001],78)
        applied,_=self.run_round(e,{6801:90.0,5001:80.0},temp=80)
        self.assertEqual(e.scores,{6801.0:0.0,5001.0:0.0})
        e=MemoryExplorer([6801,5001],78)
        e._start_round(0);first=e._next(0)
        settle=MEMORY_SETTLE_S+10
        e.step(settle,75,90,0)          # fim da acomodação: base de erros = 0
        self.assertEqual(e.step(settle+2,75,90,1),5001.0)  # erro novo -> próximo candidato
        self.assertEqual(e.scores[first],0.0)

    def test_restart_inside_window_resumes_remembered_best_without_new_round(self):
        # 21/11/2026: cada reinício do minerador refazia a rodada e passava 11 min em 810 MHz.
        e=MemoryExplorer([6801,5001,810],76,best_mhz=5001.0);e.explored_at=1000.0
        self.assertEqual(e.step(1000.0+3600,75,78.0,0),5001.0)
        self.assertEqual((e.queue,e.current_mhz),([],5001.0))
        for now in range(4700,4700+3000,2):self.assertIsNone(e.step(float(now),75,78.0,0,5001.0))
        self.assertEqual(e.explored_at,1000.0)
        # Passadas as 6 h desde a última rodada, a reexploração volta a acontecer.
        e.step(1000.0+6*3600+1,75,78.0,0,5001.0)
        self.assertEqual(e.queue,[6801.0,810.0])

    def test_restart_after_window_or_without_record_starts_a_round(self):
        e=MemoryExplorer([6801,5001,810],76,best_mhz=5001.0);e.explored_at=1000.0
        self.assertEqual(e.step(1000.0+6*3600,75,78.0,0),5001.0);self.assertEqual(e.queue,[6801.0,810.0])
        e=MemoryExplorer([6801,5001,810],76,best_mhz=5001.0)
        e.step(50.0,75,78.0,0);self.assertEqual(e.queue,[6801.0,810.0])
        # Relógio do sistema voltou para trás: registro no futuro não vale.
        e=MemoryExplorer([6801,5001,810],76,best_mhz=5001.0);e.explored_at=9000.0
        e.step(50.0,75,78.0,0);self.assertEqual(e.queue,[6801.0,810.0])

    def test_resumed_best_that_the_driver_refuses_falls_back_to_a_round(self):
        e=MemoryExplorer([6801,5001,810],76,best_mhz=5001.0);e.explored_at=1000.0
        e.step(2000.0,75,78.0,0)
        self.assertIsNone(e.step(2020.0,75,78.0,0,6801.0))  # ainda confirmando
        self.assertNotIn(5001.0,e.unreachable)
        e.step(2040.0,75,78.0,0,6801.0)
        self.assertIn(5001.0,e.unreachable);self.assertIsNone(e.best_mhz);self.assertNotEqual(e.current_mhz,5001.0)

    def test_starts_with_remembered_best_and_reexplores_after_six_hours(self):
        e=MemoryExplorer([6801,5001,405],78,best_mhz=5001)
        self.assertEqual(e.step(0,75,80,0),5001.0)
        _,end=self.run_round(e,{6801:75.0,5001:80.0,405:79.0},start=2)
        self.assertIsNone(e.step(end+10,75,80,0))
        e.step(end+6*3600+1,75,80,0)
        self.assertTrue(e.queue)

    def test_single_memory_clock_never_changes(self):
        self.assertIsNone(MemoryExplorer([5001],78).step(0,75,80,0))


class MemoryUnreachableTests(unittest.TestCase):
    def test_candidate_capped_by_driver_is_skipped(self):
        # Série 30 em CUDA (P2): pedir 7001 deixa a memória em 6801; não vale medir.
        e=MemoryExplorer([7001,6801,5001],78)
        self.assertEqual(e.step(0,75,80,0,6801),7001.0)
        self.assertIsNone(e.step(4,75,80,0,6801))
        self.assertIsNone(e.step(12,75,80,0,6801))  # diferença ainda não confirmada
        self.assertEqual(e.step(32,75,80,0,6801),6801.0)
        self.assertIn(7001.0,e.unreachable)
        self.assertNotIn(7001.0,e.scores)
        self.assertIsNone(e.step(44,75,80,0,6801))  # 6801 aplicado: segue medindo
        e._start_round(100)
        self.assertNotIn(7001.0,e.queue)  # nunca aplicado: continua fora

    def test_single_transient_reading_does_not_drop_the_best(self):
        # 06/12/2026 22:30:13: 810 travado, uma leitura de 2 s em 5001 (P5→P3). Antes, 810 saía da
        # lista até o controlador reiniciar e a placa ficou 4 dias em 5001.
        e=MemoryExplorer([7001,6801,5001,810,405],76,best_mhz=810.0);e.explored_at=1000.0
        self.assertEqual(e.step(2000.0,75,78.0,0,None),810.0)
        now=2000.0
        for _ in range(30):
            now+=2;e.step(now,75,78.0,0,810.0)
        self.assertIsNone(e.step(now+2,75,78.0,0,5001.0))
        for _ in range(30):
            now+=2;self.assertIsNone(e.step(now+2,75,78.0,0,810.0))
        self.assertNotIn(810.0,e.unreachable)
        self.assertEqual((e.best_mhz,e.current_mhz),(810.0,810.0))
        # Na reexploração 810 continua sendo o primeiro medido e 6801/5001 seguem na fila.
        e.step(1000.0+6*3600+1,75,78.0,0,810.0)
        self.assertEqual(e.current_mhz,810.0);self.assertEqual(e.queue,[7001.0,6801.0,5001.0,405.0])

    def test_proven_clock_dropped_by_long_idle_returns_next_round(self):
        # Pool fora por 1 min: a placa cai para 405 com 810 travado. Sai desta rodada, volta na próxima.
        e=MemoryExplorer([6801,5001,810],76,best_mhz=810.0);e.explored_at=1000.0
        e.step(2000.0,75,78.0,0,None)
        now=2000.0
        for _ in range(10):
            now+=2;e.step(now,75,78.0,0,810.0)
        for _ in range(15):
            now+=2;e.step(now,75,None,0,405.0)
        self.assertIn(810.0,e.unreachable);self.assertNotEqual(e.current_mhz,810.0)
        self.assertNotIn(810.0,e.queue)  # fora desta rodada
        for _ in range(2000):  # termina a rodada com 6801/5001 lidos como aplicados
            now+=2;e.step(now,75,78.0,0,e.current_mhz)
        self.assertFalse(e.queue);self.assertIn(e.best_mhz,(6801.0,5001.0))
        e.step(now+6*3600,75,78.0,0,e.current_mhz)  # reexploração: 810 volta à fila
        self.assertNotIn(810.0,e.unreachable);self.assertIn(810.0,e.queue)


class ProfitObjectiveTests(unittest.TestCase):
    def test_profit_prefers_low_power_memory_when_hashrate_is_close(self):
        # Medido em 07/11/2026: 6801 -> 75,8 TH/s @170 W; 810 -> 75,25 TH/s @152 W. R$0,11/TH/s/dia, R$0,90/kWh.
        def run(objective):
            e=MemoryExplorer([6801,810],78,objective=objective,revenue_per_ths_day=0.1104,price_kwh=0.90)
            data={6801:(75.8,170.0),810:(75.25,152.0)};now=0.0
            for _ in range(3000):
                rate,watts=data.get(e.current_mhz,(None,None))
                e.step(now,75,rate,0,None,watts)
                if not e.queue and e.best_mhz is not None and e.current_mhz==e.best_mhz and e.scores:break
                now+=2
            return e
        self.assertEqual(run("hashrate").best_mhz,6801)
        self.assertEqual(run("profit").best_mhz,810)

    def test_profit_without_price_scores_hashrate(self):
        e=MemoryExplorer([6801,810],78,objective="profit",revenue_per_ths_day=0.11,price_kwh=None)
        self.assertEqual(e.score(75.0,170.0),75.0)
        e.price_kwh=0.9
        self.assertAlmostEqual(e.score(75.0,170.0),75*0.11-170*24/1000*0.9)


class OptimizationSettingsTests(unittest.TestCase):
    def test_profit_requires_price_and_revenue(self):
        from gpu_agent import read_optimization
        with tempfile.TemporaryDirectory() as folder:
            settings=Path(folder)/"settings.json";finance=Path(folder)/"finance-latest.json"
            finance.write_text(json.dumps({"forecast":{"brl_day":8.32,"hashrate_ths":75.36}}),encoding="utf-8")
            settings.write_text(json.dumps({"optimize_for":"profit","electricity_price_brl_kwh":0.9}),encoding="utf-8")
            objective,price,revenue=read_optimization(settings,finance)
            self.assertEqual((objective,price),("profit",0.9))
            self.assertAlmostEqual(revenue,8.32/75.36)
            settings.write_text(json.dumps({"optimize_for":"profit"}),encoding="utf-8")
            self.assertEqual(read_optimization(settings,finance)[0],"hashrate")
            finance.write_text("  ",encoding="utf-8")
            settings.write_text(json.dumps({"optimize_for":"profit","electricity_price_brl_kwh":0.9}),encoding="utf-8")
            self.assertEqual(read_optimization(settings,finance)[0],"hashrate")


class RememberedUnreachableTests(unittest.TestCase):
    def test_remembered_best_that_driver_caps_is_dropped(self):
        e=MemoryExplorer([7001,6801,5001],78,best_mhz=7001)
        self.assertEqual(e.step(0,75,80,0,6801),7001.0)
        self.assertIsNone(e.step(12,75,80,0,6801))
        self.assertEqual(e.step(32,75,80,0,6801),6801.0)
        self.assertIsNone(e.best_mhz)
        self.assertIn(7001.0,e.unreachable)
        self.assertEqual(e.queue,[5001.0])


class MemoryTieTests(unittest.TestCase):
    def test_hashrate_tie_prefers_lower_power(self):
        # 07/11/2026: 6801 -> 75,34 TH/s @164 W; 810 -> 75,23 TH/s @152 W: empate, fica 810.
        e=MemoryExplorer([6801,810],78)
        data={6801:(75.34,164.0),810:(75.23,152.0)};now=0.0
        for _ in range(3000):
            rate,watts=data.get(e.current_mhz,(None,None))
            e.step(now,75,rate,0,None,watts)
            if not e.queue and e.best_mhz is not None and e.current_mhz==e.best_mhz and len(e.scores)==2:break
            now+=2
        self.assertEqual(e.best_mhz,810.0)


def _run_rounds(explorer, hours, rate, temp=lambda clock, since: 74.0, step=10.0):
    """Passos de `step` s por `hours` h; devolve (hora, clock) de cada troca pedida."""
    changes, now = [], 0.0
    while now < hours * 3600:
        current = explorer.current_mhz or 810.0
        since = now - explorer.applied_at
        out = explorer.step(now, temp(current, since), rate(current), 0, current, 176.0 if current > 1000 else 153.0)
        if out is not None:
            changes.append((round(now / 3600, 2), out))
        now += step
    return changes


class MemoryLoserTests(unittest.TestCase):
    """Perdedor seguido é suspenso por rodadas crescentes; teste quente sai em segundos.

    Números da RTX 3070 em 05-12/12/2026 (simulação, não medição nova): 810 MHz ~78,5 TH/s
    a 153 W; 6801 MHz ~77,4 TH/s a 171-176 W, passando de 77 °C nos primeiros minutos."""

    def test_loser_is_skipped_for_growing_rounds(self):
        e = MemoryExplorer([6801, 810], 76.0, best_mhz=810.0)
        changes = _run_rounds(e, 100, lambda clock: 77.4 if clock > 1000 else 78.5)
        probes = [hour for hour, clock in changes if clock == 6801.0]
        gaps = [round(b - a) for a, b in zip(probes, probes[1:])]
        self.assertEqual(gaps, [6, 12, 18, 30, 30])
        self.assertEqual(e.best_mhz, 810.0)

    def test_winner_clears_its_streak(self):
        e = MemoryExplorer([6801, 810], 76.0, best_mhz=810.0)
        e.losses, e.skip = {6801.0: 3}, {}
        _run_rounds(e, 0.5, lambda clock: 80.0 if clock > 1000 else 78.5)
        self.assertEqual(e.best_mhz, 6801.0)
        self.assertNotIn(6801.0, e.losses)
        self.assertEqual(e.losses.get(810.0), 1)

    def test_old_measurement_is_never_skipped(self):
        e = MemoryExplorer([6801, 810], 76.0, best_mhz=810.0)
        e.skip, e.measured_at = {6801.0: 4}, {6801.0: -80 * 3600.0}
        e._start_round(0.0)
        self.assertEqual(e.queue, [810.0, 6801.0])
        self.assertNotIn(6801.0, e.skip)

    def test_hot_candidate_is_dropped_within_seconds(self):
        # Como em 12/12/2026 13:12: 6801 passou de 77 °C aos 32 s e ficou acima por 84 leituras.
        e = MemoryExplorer([6801, 810], 76.0, best_mhz=810.0)
        temp = lambda clock, since: 77.5 if clock > 1000 and since >= 30 else 74.0
        changes = _run_rounds(e, 0.4, lambda clock: 77.4 if clock > 1000 else 78.5, temp, step=2.0)
        start = next(hour for hour, clock in changes if clock == 6801.0)
        back = next(hour for hour, clock in changes if clock == 810.0 and hour > start)
        self.assertLess((back - start) * 3600, 60)
        self.assertEqual(e.scores[6801.0], 0.0)
        self.assertEqual(e.best_mhz, 810.0)

    def test_hot_incumbent_is_not_aborted(self):
        # O melhor atual é a referência: calor nele fica com o controle do núcleo.
        e = MemoryExplorer([6801, 810], 76.0, best_mhz=810.0)
        temp = lambda clock, since: 77.5 if clock < 1000 and since < 60 else 74.0
        changes = _run_rounds(e, 0.4, lambda clock: 77.4 if clock > 1000 else 78.5, temp, step=2.0)
        self.assertEqual([clock for _, clock in changes][:2], [810.0, 6801.0])
        self.assertGreater(e.scores.get(810.0, 0), 0)

    def test_short_spike_does_not_abort(self):
        e = MemoryExplorer([6801, 810], 76.0, best_mhz=810.0)
        temp = lambda clock, since: 77.5 if clock > 1000 and 30 <= since < 34 else 74.0
        _run_rounds(e, 0.4, lambda clock: 77.4 if clock > 1000 else 78.5, temp, step=2.0)
        self.assertGreater(e.scores[6801.0], 0)
