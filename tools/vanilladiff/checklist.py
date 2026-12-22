import json
import tomllib
from dataclasses import dataclass
from pathlib import Path

from change import KINDS, Change

STATUSES = ("pending", "ported", "no-impact")
FIELDS = {"id", "kind", "digest", "owners", "status", "note"}
TOP_LEVEL = {"old", "new", "change"}


@dataclass
class Entry:
    id: str
    kind: str
    digest: str
    owners: list[str]
    status: str
    note: str


def path_of(folder: Path, old: str, new: str) -> Path:
    return folder / f"{old}-{new}.toml"


def _entry(table: dict, path: Path) -> Entry:
    if set(table) != FIELDS:
        raise SystemExit(f"{path}: an entry has fields {sorted(table)}, expected {sorted(FIELDS)}")
    entry = Entry(**table)
    if entry.kind not in KINDS:
        raise SystemExit(f"{path}: {entry.id} has kind {entry.kind}, expected one of {KINDS}")
    if entry.status not in STATUSES:
        raise SystemExit(f"{path}: {entry.id} has status {entry.status}, expected one of {STATUSES}")
    return entry


def read(path: Path, old: str, new: str) -> list[Entry]:
    if not path.exists():
        return []
    table = tomllib.loads(path.read_text(encoding="utf-8"))
    if set(table) - TOP_LEVEL or table.get("old") != old or table.get("new") != new:
        raise SystemExit(f"{path}: expected old = {old!r}, new = {new!r} and [[change]] entries only")
    entries = [_entry(entry, path) for entry in table.get("change", [])]
    ids = [entry.id for entry in entries]
    if len(set(ids)) != len(ids):
        raise SystemExit(f"{path}: an id is listed twice")
    return entries


def merged(previous: list[Entry], changes: list[Change], owners_of) -> list[Entry]:
    known = {entry.id: entry for entry in previous}
    entries = []
    for change in sorted(changes, key=lambda change: change.id):
        before = known.get(change.id)
        kept = before is not None and before.digest == change.digest
        entries.append(
            Entry(
                id=change.id,
                kind=change.kind,
                digest=change.digest,
                owners=owners_of(change.id),
                status=before.status if kept else "pending",
                note=before.note if before else "",
            )
        )
    return entries


def _string(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def write(path: Path, old: str, new: str, entries: list[Entry]) -> None:
    lines = [
        f"# What changed from vanilla {old} to {new}, written by tools/vanilladiff scan. Set each status to ported or",
        "# no-impact once Calcite follows the change, with a note naming the commit or the reason; a scan keeps both",
        "# while the change stays the same and sets it back to pending when it differs.",
        f"old = {_string(old)}",
        f"new = {_string(new)}",
    ]
    for entry in entries:
        owners = ", ".join(_string(owner) for owner in entry.owners)
        lines += [
            "",
            "[[change]]",
            f"id = {_string(entry.id)}",
            f"kind = {_string(entry.kind)}",
            f"digest = {_string(entry.digest)}",
            f"owners = [{owners}]",
            f"status = {_string(entry.status)}",
            f"note = {_string(entry.note)}",
        ]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(("\n".join(lines) + "\n").encode("utf-8"))
