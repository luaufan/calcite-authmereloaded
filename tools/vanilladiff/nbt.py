import gzip
import struct

END, BYTE, SHORT, INT, LONG, FLOAT, DOUBLE, BYTE_ARRAY, STRING, LIST, COMPOUND, INT_ARRAY, LONG_ARRAY = range(13)
SCALARS = {BYTE: ">b", SHORT: ">h", INT: ">i", LONG: ">q", FLOAT: ">f", DOUBLE: ">d"}
ARRAYS = {BYTE_ARRAY: ">b", INT_ARRAY: ">i", LONG_ARRAY: ">q"}


class _Reader:
    def __init__(self, data: bytes):
        self.data = data
        self.position = 0

    def take(self, size: int) -> bytes:
        chunk = self.data[self.position : self.position + size]
        if len(chunk) != size:
            raise ValueError("NBT ends early")
        self.position += size
        return chunk

    def unpack(self, form: str) -> int | float:
        return struct.unpack(form, self.take(struct.calcsize(form)))[0]

    def string(self) -> str:
        return self.take(int(self.unpack(">H"))).decode("utf-8", "surrogatepass")

    def payload(self, tag: int) -> object:
        if tag in SCALARS:
            return self.unpack(SCALARS[tag])
        if tag in ARRAYS:
            count = int(self.unpack(">i"))
            return [self.unpack(ARRAYS[tag]) for _ in range(count)]
        if tag == STRING:
            return self.string()
        if tag == LIST:
            element = int(self.unpack(">b"))
            count = int(self.unpack(">i"))
            return [self.payload(element) for _ in range(count)]
        if tag == COMPOUND:
            compound = {}
            while (child := int(self.unpack(">b"))) != END:
                name = self.string()
                compound[name] = self.payload(child)
            return compound
        raise ValueError(f"unknown NBT tag {tag}")


def read(data: bytes) -> dict:
    if data[:2] == b"\x1f\x8b":
        data = gzip.decompress(data)
    reader = _Reader(data)
    if int(reader.unpack(">b")) != COMPOUND:
        raise ValueError("NBT root isn't a compound")
    reader.string()
    root = reader.payload(COMPOUND)
    if not isinstance(root, dict):
        raise TypeError("NBT root isn't a compound")
    return root
