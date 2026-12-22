import re
import sys
import tomllib
from pathlib import Path
from statistics import median

BUDGET = Path(__file__).resolve().parent / "budget.toml"
FIGURES = (
    ("average", "average tick", "ms"),
    ("p99", "worst P99", "ms"),
    ("cpu", "CPU", "% of a core"),
    ("memory", "memory", "MB"),
)


def load_budget() -> dict:
    budget = tomllib.loads(BUDGET.read_text(encoding="utf-8"))
    for key in ("players", "seconds", "runs", "quiet-load", "quiet-wait-minutes", "figures"):
        if key not in budget:
            raise SystemExit(f"budget.toml needs {key}")
    for figure, _, _ in FIGURES:
        for key in ("baseline", "worse-percent"):
            if key not in budget["figures"].get(figure, {}):
                raise SystemExit(f"budget.toml needs {key} in [figures.{figure}]")
    return budget


def measure(log: Path, report: Path) -> dict:
    text = log.read_text(encoding="utf-8", errors="replace")
    resources = report.read_text(encoding="utf-8", errors="replace")
    averages = [float(value) for value in re.findall(r"Average time per tick: ([0-9.]+)ms", text)]
    p99s = [float(value) for value in re.findall(r"P99: ([0-9.]+)ms", text)]
    cpu = re.search(r"CPU (\d+)% of one core", resources)
    memory = re.search(r"settled: (\d+) MB resident", resources)
    if not averages or not p99s or cpu is None or memory is None:
        raise SystemExit("budget: no measurement, the run answered no tick query")
    return {
        "average": sum(averages) / len(averages),
        "p99": max(p99s),
        "cpu": float(cpu[1]),
        "memory": float(memory[1]),
    }


def main() -> None:
    budget = load_budget()
    if sys.argv[1] == "load":
        print(budget["players"], budget["seconds"], budget["runs"], budget["quiet-load"], budget["quiet-wait-minutes"])
        return
    files = [Path(argument) for argument in sys.argv[2:]]
    runs = [measure(log, report) for log, report in zip(files[::2], files[1::2])]
    worse = []
    better = []
    parts = []
    for key, name, unit in FIGURES:
        figure = budget["figures"][key]
        measured = median(run[key] for run in runs)
        change = 100 * (measured / figure["baseline"] - 1)
        parts.append(f"{name} {measured:.1f} {unit} ({change:+.0f}%)")
        if change > figure["worse-percent"]:
            worse.append(f"{name} {change:.0f}% worse than the baseline")
        elif change < -figure["worse-percent"]:
            better.append(name)
    verdict = "BROKEN: " + "; ".join(worse) if worse else "ok"
    print(f"budget: {verdict}; {', '.join(parts)}")
    if better:
        print(f"budget: STALE baseline, lower it in tools/budget.toml: {', '.join(better)}")


if __name__ == "__main__":
    main()
