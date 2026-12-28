# Perf-gate report

Сгенерирован: 2026-12-28T14:23:53Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `dac68ab-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.1373 ms | 1.1454 ms | -0.71% | ≤ 120 ms | ok |
| Размер release-бинаря | 319360 B | 319360 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc --stats`) | 1584 KiB | 1584 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости (`cargo tree`) | 15 | 15 | +0.00% | ≤ 40 | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.16 ns | 7.12 ns | +0.56% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1889808.91 ns | 1883207.45 ns | +0.35% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 4647.66 ns | 4622.02 ns | +0.55% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5308458.17 ns | 5311127.70 ns | -0.05% | регрессия ≤ 5% | ok |

Результат: **PASS**.
