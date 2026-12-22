import sys
from pathlib import Path

from change import Change, compared
from config import Config
from java_members import HEADER, TypeDecl, normalized, parse, without_comments

WHOLE_FILE = "<file>"


def _files(source: Path, config: Config) -> dict[str, Path]:
    found = {}
    for root in config.java_roots:
        for file in (source / root).rglob("*.java"):
            relative = file.relative_to(source).as_posix()
            if not relative.startswith(config.skip_java):
                found[relative] = file
    return found


def _package(relative: str) -> str:
    return relative.rsplit("/", 1)[0].replace("/", ".")


def _read(path: Path | None) -> str | None:
    return path.read_text(encoding="utf-8", errors="surrogateescape") if path else None


def _types(relative: str, source: str | None) -> dict[str, TypeDecl] | None:
    if source is None:
        return {}
    try:
        return parse(source)
    except (ValueError, KeyError, IndexError) as error:
        print(f"warning: {relative} doesn't parse ({error}), compared as a whole file", file=sys.stderr)
        return None


def _type_text(decl: TypeDecl) -> str:
    return "\n".join([decl.header, *decl.members.values()])


def _type_changes(base: str, old: dict[str, TypeDecl], new: dict[str, TypeDecl]) -> list[Change]:
    changes = []
    for name in sorted(old.keys() | new.keys()):
        old_decl, new_decl = old.get(name), new.get(name)
        if old_decl is None or new_decl is None:
            present = old if new_decl is None else new
            absent = new if new_decl is None else old
            parents = [name.rsplit(".", depth)[0] for depth in range(1, name.count(".") + 1)]
            if any(parent in present and parent not in absent for parent in parents):
                continue
            change = compared(
                f"{base}.{name}",
                normalized(_type_text(old_decl)) if old_decl else None,
                normalized(_type_text(new_decl)) if new_decl else None,
            )
            if change:
                changes.append(change)
            continue
        header = compared(f"{base}.{name}#{HEADER}", normalized(old_decl.header), normalized(new_decl.header))
        if header:
            changes.append(header)
        for key in sorted(old_decl.members.keys() | new_decl.members.keys()):
            old_text, new_text = old_decl.members.get(key), new_decl.members.get(key)
            change = compared(
                f"{base}.{name}#{key}",
                normalized(old_text) if old_text is not None else None,
                normalized(new_text) if new_text is not None else None,
            )
            if change:
                changes.append(change)
    return changes


def java_changes(old_source: Path, new_source: Path, config: Config) -> list[Change]:
    old_files, new_files = _files(old_source, config), _files(new_source, config)
    changes = []
    for relative in sorted(old_files.keys() | new_files.keys()):
        old_path, new_path = old_files.get(relative), new_files.get(relative)
        old_text, new_text = _read(old_path), _read(new_path)
        if old_text == new_text:
            continue
        package = _package(relative)
        old_types, new_types = _types(relative, old_text), _types(relative, new_text)
        if old_types is None or new_types is None:
            stem = relative.rsplit("/", 1)[-1].removesuffix(".java")
            change = compared(
                f"java:{package}.{stem}#{WHOLE_FILE}",
                normalized(without_comments(old_text)) if old_text is not None else None,
                normalized(without_comments(new_text)) if new_text is not None else None,
            )
            changes.extend([change] if change else [])
            continue
        changes.extend(_type_changes(f"java:{package}", old_types, new_types))
    return changes


def _locate(id_: str) -> tuple[str, str, str]:
    path, _, member = id_.removeprefix("java:").partition("#")
    parts = path.split(".")
    first_type = next(index for index, part in enumerate(parts) if part[:1].isupper())
    return "/".join(parts[:first_type]) + f"/{parts[first_type]}.java", ".".join(parts[first_type:]), member


def java_texts(id_: str, old_source: Path, new_source: Path) -> tuple[str | None, str | None]:
    relative, qualified, member = _locate(id_)
    texts = []
    for source in (old_source, new_source):
        path = source / relative
        text = _read(path) if path.is_file() else None
        if text is None:
            texts.append(None)
        elif member == WHOLE_FILE:
            texts.append(without_comments(text))
        else:
            decl = parse(text).get(qualified)
            if decl is None:
                texts.append(None)
            elif member == "":
                texts.append(_type_text(decl))
            elif member == HEADER:
                texts.append(decl.header)
            else:
                texts.append(decl.members.get(member))
    return texts[0], texts[1]
