# Perf-gate report

Сгенерирован: 2026-12-28T11:37:29Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `fe1c11a-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.1678 ms | 1.1824 ms | -1.23% | ≤ 120 ms | ok |
| Размер release-бинаря | 319360 B | 319360 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc --stats`) | 1584 KiB | 1584 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости (`cargo tree`) | 11 | 11 | +0.00% | ≤ 40 | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.26 ns | 7.34 ns | -1.13% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1932953.29 ns | 1917397.05 ns | +0.81% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 4846.61 ns | 4811.22 ns | +0.74% | регрессия ≤ 5% | ok |

Результат: **PASS**.
