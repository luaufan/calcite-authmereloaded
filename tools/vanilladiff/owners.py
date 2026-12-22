import os
import re
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path

from config import ROOT, Config

BACKTICKED = re.compile(r"`([^`\n]+)`")
SENTENCE_END = re.compile(r"(?<=[.;])\s+(?=[A-Z`(])")
MENTION = re.compile(r"^([A-Z][\w$]*(?:\.[\w$]+)*)(?:\(.*\))?$")
SKIPPED_PARTS = ("target", "tests", ".git")
MOST_CANDIDATES = 3
MOST_OWNERS = 4


@dataclass(frozen=True)
class _Sentence:
    members: frozenset[tuple[str, str]]
    paths: tuple[str, ...]


def _path_index() -> dict[str, list[str]]:
    index: dict[str, list[str]] = defaultdict(list)
    for folder, folders, files in os.walk(ROOT / "crates"):
        folders[:] = [name for name in folders if name not in SKIPPED_PARTS]
        base = Path(folder).relative_to(ROOT).as_posix()
        for posix in [base, *(f"{base}/{name}" for name in files)]:
            parts = posix.split("/")
            for start in range(len(parts)):
                index["/".join(parts[start:])].append(posix)
    return index


class Owners:
    def __init__(self, config: Config):
        self.rules = sorted(config.owners, key=lambda rule: len(rule.prefix), reverse=True)
        self.by_class: dict[str, list[_Sentence]] = defaultdict(list)
        paths = _path_index()
        for line in config.architecture.read_text(encoding="utf-8").splitlines():
            for sentence in SENTENCE_END.split(line):
                self._index(sentence, paths)

    def _index(self, sentence: str, paths: dict[str, list[str]]) -> None:
        classes, members, owned = set(), set(), []
        for token in BACKTICKED.findall(sentence):
            mention = MENTION.match(token)
            if mention:
                parts = mention.group(1).split(".")
                names = [part for part in parts if part[:1].isupper()]
                classes.update(names)
                if not parts[-1][:1].isupper():
                    members.add((names[-1], parts[-1]))
                continue
            if "/" in token or token.endswith(".rs"):
                candidates = paths.get(token.strip("./"), [])
                if 0 < len(candidates) <= MOST_CANDIDATES:
                    owned.extend(path for path in candidates if path not in owned)
        if owned:
            for name in classes:
                self.by_class[name].append(_Sentence(frozenset(members), tuple(owned)))

    def _documented(self, id_: str) -> list[str]:
        path, _, member = id_.removeprefix("java:").partition("#")
        classes = [part for part in path.split(".") if part[:1].isupper()]
        method = member.split("(", 1)[0]
        found: list[str] = []
        for name in reversed(classes):
            sentences = self.by_class.get(name, [])
            exact = [sentence for sentence in sentences if (name, method) in sentence.members]
            for sentence in exact + sentences:
                found.extend(owned for owned in sentence.paths if owned not in found)
        return found

    def of(self, id_: str) -> list[str]:
        owners = self._documented(id_)[:MOST_OWNERS] if id_.startswith("java:") else []
        rule = next((rule for rule in self.rules if id_.startswith(rule.prefix)), None)
        if rule:
            owners.extend(path for path in rule.paths if path not in owners)
        return owners
