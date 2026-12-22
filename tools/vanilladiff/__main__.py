import argparse
import difflib
import sys
import textwrap
from collections import Counter
from pathlib import Path

import checklist
from config import Config, load
from data_files import data_changes, data_texts
from java_changes import java_changes, java_texts
from owners import Owners

STATUS_LIMIT = 60


def _version(config: Config, name: str) -> Path:
    folder = config.vanilla / name
    for part in ("src", "generated"):
        if not (folder / part).is_dir():
            raise SystemExit(f"{folder / part} is missing: run tools/vanilla.sh for {name} first")
    return folder


def _checklist(config: Config, old: str, new: str) -> tuple[Path, list[checklist.Entry]]:
    path = checklist.path_of(config.checklists, old, new)
    return path, checklist.read(path, old, new)


def scan(config: Config, old: str, new: str) -> None:
    old_folder, new_folder = _version(config, old), _version(config, new)
    path, previous = _checklist(config, old, new)
    changes = java_changes(old_folder / "src", new_folder / "src", config) + data_changes(old_folder, new_folder, config)
    owners = Owners(config)
    entries = checklist.merged(previous, changes, owners.of)
    checklist.write(path, old, new, entries)
    statuses = Counter(entry.status for entry in entries)
    print(f"{path.relative_to(config.checklists.parent).as_posix()}: {len(entries)} changes, {dict(statuses)}")


def status(config: Config, old: str, new: str, owner: str | None, every: bool) -> None:
    path, entries = _checklist(config, old, new)
    if not entries:
        raise SystemExit(f"{path} has no changes: run scan first")
    print(f"{len(entries)} changes: {dict(Counter(entry.status for entry in entries))}")
    shown = [
        entry
        for entry in entries
        if (every or entry.status == "pending") and (owner is None or any(path.startswith(owner) for path in entry.owners))
    ]
    by_owner = Counter(entry.owners[0] if entry.owners else "(no owner)" for entry in shown)
    for name, count in by_owner.most_common():
        print(f"  {count:6}  {name}")
    for entry in shown[:STATUS_LIMIT]:
        print(f"{entry.status:9} {entry.kind:8} {entry.id}")
    if len(shown) > STATUS_LIMIT:
        print(f"... and {len(shown) - STATUS_LIMIT} more")


def _lines(text: str | None) -> list[str]:
    return textwrap.dedent(text).strip("\n").splitlines() if text is not None else []


def _matching(entries: list[checklist.Entry], query: str) -> list[checklist.Entry]:
    return [entry for entry in entries if entry.id == query] or [entry for entry in entries if query in entry.id]


def show(config: Config, old: str, new: str, query: str) -> None:
    _, entries = _checklist(config, old, new)
    matches = _matching(entries, query)
    if len(matches) != 1:
        listed = "\n".join(entry.id for entry in matches[:20])
        raise SystemExit(f"{len(matches)} changes match {query!r}" + (f":\n{listed}" if listed else ""))
    entry = matches[0]
    old_folder, new_folder = _version(config, old), _version(config, new)
    if entry.id.startswith("java:"):
        old_text, new_text = java_texts(entry.id, old_folder / "src", new_folder / "src")
    else:
        old_text, new_text = data_texts(entry.id, old_folder, new_folder, config)
    print(f"{entry.id}\nstatus {entry.status}, owners {', '.join(entry.owners) or 'none'}")
    if entry.note:
        print(f"note: {entry.note}")
    diff = difflib.unified_diff(_lines(old_text), _lines(new_text), old, new, lineterm="", n=4)
    sys.stdout.writelines(f"{line}\n" for line in diff)


def mark(config: Config, old: str, new: str, query: str, state: str, note: str) -> None:
    if state not in checklist.STATUSES:
        raise SystemExit(f"status must be one of {checklist.STATUSES}")
    path, entries = _checklist(config, old, new)
    matches = _matching(entries, query)
    if not matches:
        raise SystemExit(f"no change matches {query!r}")
    for entry in matches:
        entry.status = state
        entry.note = note
    checklist.write(path, old, new, entries)
    print(f"{len(matches)} changes set to {state}")


def main() -> None:
    parser = argparse.ArgumentParser(prog="vanilladiff", description="What Calcite must follow between two vanilla releases")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("scan", "status", "show", "mark"):
        command = commands.add_parser(name)
        command.add_argument("old")
        command.add_argument("new")
        if name == "status":
            command.add_argument("--owner")
            command.add_argument("--all", action="store_true")
        if name in ("show", "mark"):
            command.add_argument("id")
        if name == "mark":
            command.add_argument("status")
            command.add_argument("note")
    arguments = parser.parse_args()
    config = load()
    if arguments.command == "scan":
        scan(config, arguments.old, arguments.new)
    elif arguments.command == "status":
        status(config, arguments.old, arguments.new, arguments.owner, arguments.all)
    elif arguments.command == "show":
        show(config, arguments.old, arguments.new, arguments.id)
    else:
        mark(config, arguments.old, arguments.new, arguments.id, arguments.status, arguments.note)


main()
