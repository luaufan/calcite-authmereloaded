import hashlib
from dataclasses import dataclass

KINDS = ("added", "removed", "changed")


@dataclass(frozen=True)
class Change:
    id: str
    kind: str
    digest: str


def digest_of(old: str | None, new: str | None) -> str:
    joined = f"{old or ''}\0{new or ''}".encode("utf-8", "surrogatepass")
    return hashlib.sha1(joined).hexdigest()[:12]


def compared(id_: str, old: str | None, new: str | None) -> Change | None:
    if old == new:
        return None
    kind = "added" if old is None else "removed" if new is None else "changed"
    return Change(id_, kind, digest_of(old, new))
