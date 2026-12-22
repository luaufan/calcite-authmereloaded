import hashlib
import json
from collections.abc import Iterator
from pathlib import Path

import nbt
from change import Change, compared
from config import Config, Split

ORDER = "<order>"


def _files(version: Path, config: Config) -> dict[str, Path]:
    found = {}
    for entry in config.data_paths:
        path = version / entry
        if path.is_file():
            found[entry] = path
        elif path.is_dir():
            for file in path.rglob("*"):
                if file.is_file():
                    found[file.relative_to(version).as_posix()] = file
    return found


def _dumped(value: object) -> str:
    return json.dumps(value, indent=1, ensure_ascii=False)


def _canonical(path: Path, config: Config) -> str:
    data = path.read_bytes()
    if path.suffix == ".json":
        return _dumped(json.loads(data))
    if path.suffix == ".nbt":
        root = nbt.read(data)
        return _dumped({key: value for key, value in root.items() if key not in config.nbt_ignored_keys})
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return f"binary {len(data)} bytes, sha1 {hashlib.sha1(data).hexdigest()}"


def _split_of(relative: str, config: Config) -> Split | None:
    return next((split for split in config.splits if split.file == relative), None)


def _keyed(path: Path | None, split: Split) -> dict[str, object]:
    if path is None:
        return {}
    value = json.loads(path.read_bytes())
    for step in split.at:
        value = value[step]
    if not isinstance(value, dict):
        raise SystemExit(f"{split.file} at {list(split.at)} isn't an object")
    return value


def entries(relative: str, old: Path | None, new: Path | None, config: Config) -> Iterator[tuple[str, str | None, str | None]]:
    split = _split_of(relative, config)
    if split is None:
        yield (
            f"data:{relative}",
            _canonical(old, config) if old else None,
            _canonical(new, config) if new else None,
        )
        return
    old_keys, new_keys = _keyed(old, split), _keyed(new, split)
    yield f"data:{relative}#{ORDER}", "\n".join(old_keys) if old else None, "\n".join(new_keys) if new else None
    for key in sorted(old_keys.keys() | new_keys.keys()):
        yield (
            f"data:{relative}#{key}",
            _dumped(old_keys[key]) if key in old_keys else None,
            _dumped(new_keys[key]) if key in new_keys else None,
        )


def data_changes(old_version: Path, new_version: Path, config: Config) -> list[Change]:
    old_files, new_files = _files(old_version, config), _files(new_version, config)
    changes = []
    for relative in sorted(old_files.keys() | new_files.keys()):
        old, new = old_files.get(relative), new_files.get(relative)
        if old and new and old.read_bytes() == new.read_bytes():
            continue
        for id_, old_text, new_text in entries(relative, old, new, config):
            change = compared(id_, old_text, new_text)
            if change:
                changes.append(change)
    return changes


def data_texts(id_: str, old_version: Path, new_version: Path, config: Config) -> tuple[str | None, str | None]:
    relative = id_.removeprefix("data:").split("#", 1)[0]
    old, new = old_version / relative, new_version / relative
    for entry_id, old_text, new_text in entries(relative, old if old.is_file() else None, new if new.is_file() else None, config):
        if entry_id == id_:
            return old_text, new_text
    raise SystemExit(f"{id_} isn't in either version")
