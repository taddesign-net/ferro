"""Uid::from_name for the family generators.

The 128-bit FNV-1a hash of the name with the UUID version 8 and variant
bits set, as ferro-core's Uid::from_name does.
"""


def uid(name):
    h = 0x6C62272E07BB014262B821756295C58D
    prime = 0x0000000001000000000000000000013B
    for b in name.encode("utf-8"):
        h = ((h ^ b) * prime) & ((1 << 128) - 1)
    h &= ~(0xF << 76)
    h &= ~(0b11 << 62)
    h |= 0x8 << 76
    h |= 0b10 << 62
    x = f"{h:032x}"
    return f"{x[0:8]}-{x[8:12]}-{x[12:16]}-{x[16:20]}-{x[20:32]}"
