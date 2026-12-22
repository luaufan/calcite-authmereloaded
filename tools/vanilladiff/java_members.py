import re
from bisect import bisect_left
from dataclasses import dataclass, field

LITERAL = r'"""(?:\\.|[^\\])*?"""|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])+\''
COMMENTS = re.compile(rf"({LITERAL})|//[^\n]*|/\*.*?\*/", re.DOTALL)
TOKENS = re.compile(rf"{LITERAL}|(?P<mark>[{{}}();]|(?<![=<>!+\-*/%&|^])=(?!=))", re.DOTALL)
LITERAL_SPLIT = re.compile(f"({LITERAL})", re.DOTALL)
SPACE_RUNS = re.compile(r"\s+")
LOOSE_SPACE = re.compile(r"(?<![\w$]) | (?![\w$])")
ANNOTATION = re.compile(r"@(?!interface\b)[\w.$]+\s*")
TYPE_DECLARATION = re.compile(r"(?:^|[\s>])(class|interface|enum|record|@interface)\s+([\w$]+)")
MODIFIERS = re.compile(
    r"\b(public|private|protected|static|final|abstract|synchronized|native|default|strictfp|transient|volatile|sealed|non-sealed)\b"
)
TRAILING_NAME = re.compile(r"([\w$]+)\s*(\[\s*\])*\s*$")
HEADER = "<header>"
ENUM_CONSTANTS = "<enum-constants>"


@dataclass
class TypeDecl:
    header: str
    members: dict[str, str] = field(default_factory=dict)


def normalized(text: str) -> str:
    parts = LITERAL_SPLIT.split(text)
    for index in range(0, len(parts), 2):
        parts[index] = LOOSE_SPACE.sub("", SPACE_RUNS.sub(" ", parts[index]))
    return "".join(parts)


def without_comments(source: str) -> str:
    return COMMENTS.sub(lambda match: match.group(1) or " ", source)


def _balanced_end(text: str, start: int, opening: str, closing: str) -> int:
    depth = 0
    for index in range(start, len(text)):
        if text[index] == opening:
            depth += 1
        elif text[index] == closing:
            depth -= 1
            if depth == 0:
                return index
    raise ValueError(f"unbalanced {opening} in {text!r}")


def _without_annotations(header: str) -> str:
    out = []
    position = 0
    while match := ANNOTATION.search(header, position):
        out.append(header[position : match.start()])
        position = match.end()
        if position < len(header) and header[position] == "(":
            position = _balanced_end(header, position, "(", ")") + 1
    out.append(header[position:])
    return "".join(out)


def _without_groups(text: str, opening: str, closing: str) -> str:
    out = []
    position = 0
    while (start := text.find(opening, position)) != -1:
        out.append(text[position:start])
        position = _balanced_end(text, start, opening, closing) + 1
    out.append(text[position:])
    return "".join(out)


def _split_top(text: str) -> list[str]:
    parts, depth, start = [], 0, 0
    for index, char in enumerate(text):
        if char in "<([":
            depth += 1
        elif char in ">)]":
            depth -= 1
        elif char == "," and depth == 0:
            parts.append(text[start:index])
            start = index + 1
    parts.append(text[start:])
    return [part for part in parts if part.strip()]


def _parameter_type(parameter: str) -> str:
    plain = MODIFIERS.sub("", _without_annotations(parameter)).strip()
    match = TRAILING_NAME.search(plain)
    kind = plain[: match.start()] if match else plain
    return normalized(kind)


def _method_key(header: str, simple: str) -> str:
    plain = _without_annotations(header)
    opening = plain.index("(")
    closing = _balanced_end(plain, opening, "(", ")")
    name_match = TRAILING_NAME.search(plain[:opening])
    name = name_match.group(1) if name_match else "<unnamed>"
    if name == simple:
        name = "<init>"
    types = ",".join(_parameter_type(parameter) for parameter in _split_top(plain[opening + 1 : closing]))
    return f"{name}({types})"


def _field_key(header: str) -> str:
    plain = _without_annotations(header)
    names = []
    for declarator in _split_top(plain):
        before_value = declarator.split("=", 1)[0]
        match = TRAILING_NAME.search(before_value)
        if match:
            names.append(match.group(1))
    return ",".join(names) or normalized(plain)


def _is_method(header: str) -> bool:
    plain = _without_annotations(header)
    opening = plain.find("(")
    return opening != -1 and "=" not in plain[:opening]


class _Scanner:
    def __init__(self, code: str):
        self.code = code
        self.tokens = [(match.start(), match.group()) for match in TOKENS.finditer(code) if match.group("mark")]
        self.positions = [position for position, _ in self.tokens]
        self.closing: dict[int, int] = {}
        stack = []
        for position, token in self.tokens:
            if token == "{":
                stack.append(position)
            elif token == "}":
                self.closing[stack.pop()] = position
        self.types: dict[str, TypeDecl] = {}

    def _next(self, position: int) -> int:
        return bisect_left(self.positions, position)

    def scan(self, start: int, end: int, kind: str, qualified: str, simple: str) -> None:
        members = self.types[qualified].members if qualified else {}
        index = self._next(start)
        header_start, parens, assigned = start, 0, False
        constants = kind == "enum"
        while index < len(self.tokens) and self.tokens[index][0] < end:
            position, token = self.tokens[index]
            if token == "(":
                parens += 1
            elif token == ")":
                parens -= 1
            elif token == "=" and parens == 0:
                assigned = True
            elif token == "{":
                closing = self.closing[position]
                if parens == 0 and not assigned and not constants:
                    self._block(header_start, position, closing, qualified, simple, members)
                    header_start = closing + 1
                index = self._next(closing + 1)
                continue
            elif token == ";" and parens == 0:
                if constants:
                    self._add(members, ENUM_CONSTANTS, self.code[header_start : position + 1])
                    constants = False
                elif qualified:
                    self._plain(header_start, position, simple, members)
                header_start, assigned = position + 1, False
            index += 1
        if constants and self.code[header_start:end].strip():
            self._add(members, ENUM_CONSTANTS, self.code[header_start:end])

    def _add(self, members: dict[str, str], key: str, text: str) -> None:
        unique, count = key, 1
        while unique in members:
            count += 1
            unique = f"{key}#{count}"
        members[unique] = text

    def _block(self, header_start: int, opening: int, closing: int, qualified: str, simple: str, members: dict[str, str]) -> None:
        header = self.code[header_start:opening]
        plain = _without_annotations(header)
        declaration = TYPE_DECLARATION.search(_without_groups(_without_groups(plain, "(", ")"), "<", ">"))
        if declaration:
            kind, name = declaration.groups()
            child = f"{qualified}.{name}" if qualified else name
            self.types[child] = TypeDecl(header)
            self.scan(opening + 1, closing, kind, child, name)
            return
        if not qualified:
            return
        text = self.code[header_start : closing + 1]
        bare = MODIFIERS.sub("", plain).strip()
        if "(" in plain:
            self._add(members, _method_key(header, simple), text)
        elif bare == "":
            self._add(members, "<clinit>" if "static" in plain else "<init-block>", text)
        elif bare == simple:
            self._add(members, "<init>compact", text)
        else:
            self._add(members, f"<block {normalized(bare)}>", text)

    def _plain(self, header_start: int, semicolon: int, simple: str, members: dict[str, str]) -> None:
        header = self.code[header_start:semicolon]
        if not header.strip():
            return
        key = _method_key(header, simple) if _is_method(header) else _field_key(header)
        self._add(members, key, self.code[header_start : semicolon + 1])


def parse(source: str) -> dict[str, TypeDecl]:
    scanner = _Scanner(without_comments(source))
    scanner.scan(0, len(scanner.code), "file", "", "")
    return scanner.types
