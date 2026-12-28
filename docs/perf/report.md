# Perf-gate report

Сгенерирован: 2026-12-28T10:32:07Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `0bf2931-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.1776 ms | 1.1750 ms | +0.22% | ≤ 120 ms | ok |
| Размер release-бинаря | 319360 B | 319360 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc --stats`) | 1584 KiB | 1584 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости (`cargo tree`) | 5 | 5 | +0.00% | ≤ 40 | ok |
| Бенч `mc_util_non_blank` | 4826.51 ns | 4809.97 ns | +0.34% | регрессия ≤ 5% | ok |

Результат: **PASS**.
