#!/usr/bin/env python3
"""Copy the TraceX Trace Management Library (TML) into tml/ and make it build on Linux.

The library is plain C (in a .cpp file) written for Windows, where `unsigned long` is 32 bits.
On 64-bit Linux it is 64 bits, which changes wrap-around arithmetic and 0xFFFFFFFF checks, so every
`unsigned long` becomes `tml_u32` (uint32_t). Nothing else in the algorithms is changed.

Usage: tools/vendor_tml.py <path to tracex/src/ELTMLManaged>
"""
import re
import sys
from pathlib import Path

if len(sys.argv) != 2:
    sys.exit(__doc__)
src = Path(sys.argv[1])
dst = Path(__file__).resolve().parent.parent / "tml"
dst.mkdir(exist_ok=True)

COMPAT = '#include "tml_compat.h"\n'


def patch(text: str) -> str:
    text = text.replace("\r\n", "\n")
    text = text.replace('#include "stdafx.h"\n', "")
    text = text.replace('#include "ELTMLManaged.h"\n', COMPAT)
    text = text.replace("unsigned long long", "uint64_t")
    text = re.sub(r"\bunsigned long\b", "tml_u32", text)
    text = re.sub(r"\bULONG_MAX\b", "UINT32_MAX", text)
    text = re.sub(r"\b_int64\b", "int64_t", text)
    # printf formats for the (now 32-bit) values: %lu / %08lX -> %u / %08X
    text = re.sub(r"%(-?\d*)l([uxXd])", r"%\1\2", text)
    # HEX/S-record conversion used a fixed file in the current directory.
    text = text.replace('fopen("trxtempfile501.txt", "wb+")', "tmpfile()")
    return text


for name in ("tml_library.cpp", "tml_library.h"):
    t = patch((src / name).read_text(encoding="latin-1"))
    if name == "tml_library.h" and COMPAT not in t:
        t = t.replace("#define TML_LIBRARY_H\n", "#define TML_LIBRARY_H\n" + COMPAT, 1)
    (dst / name).write_text(t, encoding="latin-1")
    print("wrote", dst / name)
