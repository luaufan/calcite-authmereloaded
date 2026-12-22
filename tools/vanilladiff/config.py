import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CONFIG = Path(__file__).resolve().parent / "config.toml"
KEYS = {"vanilla", "checklists", "architecture", "java_roots", "skip_java", "data_paths", "nbt_ignored_keys", "split", "owner"}
ID_KINDS = ("java:", "data:")


@dataclass(frozen=True)
class Split:
    file: str
    at: tuple[str, ...]


@dataclass(frozen=True)
class OwnerRule:
    prefix: str
    paths: tuple[str, ...]


@dataclass(frozen=True)
class Config:
    vanilla: Path
    checklists: Path
    architecture: Path
    java_roots: tuple[str, ...]
    skip_java: tuple[str, ...]
    data_paths: tuple[str, ...]
    nbt_ignored_keys: frozenset[str]
    splits: tuple[Split, ...]
    owners: tuple[OwnerRule, ...]


def _strings(table: dict, key: str) -> tuple[str, ...]:
    value = table.get(key)
    if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
        raise SystemExit(f"{CONFIG.name}: {key} must be a list of strings")
    return tuple(value)


def _string(table: dict, key: str) -> str:
    value = table.get(key)
    if not isinstance(value, str) or not value:
        raise SystemExit(f"{CONFIG.name}: {key} must be a non-empty string")
    return value


def _owner(table: dict) -> OwnerRule:
    prefix = _string(table, "prefix")
    if not prefix.startswith(ID_KINDS):
        raise SystemExit(f"{CONFIG.name}: owner prefix {prefix} must start with one of {ID_KINDS}")
    paths = _strings(table, "paths")
    for path in paths:
        if not (ROOT / path).exists():
            raise SystemExit(f"{CONFIG.name}: owner path {path} of {prefix} doesn't exist")
    return OwnerRule(prefix, paths)


def load() -> Config:
    table = tomllib.loads(CONFIG.read_text(encoding="utf-8"))
    unknown = set(table) - KEYS
    if unknown:
        raise SystemExit(f"{CONFIG.name}: unknown keys {sorted(unknown)}")
    architecture = ROOT / _string(table, "architecture")
    if not architecture.is_file():
        raise SystemExit(f"{CONFIG.name}: {architecture} doesn't exist")
    splits = tuple(Split(_string(entry, "file"), _strings(entry, "at")) for entry in table.get("split", []))
    owners = tuple(_owner(entry) for entry in table.get("owner", []))
    prefixes = [owner.prefix for owner in owners]
    if len(set(prefixes)) != len(prefixes):
        raise SystemExit(f"{CONFIG.name}: an owner prefix is listed twice")
    return Config(
        vanilla=ROOT / _string(table, "vanilla"),
        checklists=ROOT / _string(table, "checklists"),
        architecture=architecture,
        java_roots=_strings(table, "java_roots"),
        skip_java=_strings(table, "skip_java"),
        data_paths=_strings(table, "data_paths"),
        nbt_ignored_keys=frozenset(_strings(table, "nbt_ignored_keys")),
        splits=splits,
        owners=owners,
    )
