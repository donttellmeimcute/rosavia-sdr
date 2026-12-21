"""Prepare the reference TETRA speech codec using the published ETSI archive."""
import hashlib
import io
from pathlib import Path
import re
import subprocess
import sys
import zipfile

url = "https://www.etsi.org/deliver/etsi_en/300300_300399/30039502/01.03.01_60/en_30039502v010301p0.zip"
digest = "1fe18c4773c8ccb52ef23ca5b4a0b0841b38d54ddd5d9c7d86eb8b060f132f39"
target = Path(__file__).resolve().parents[1] / "core/native/etsi"

if len(sys.argv) > 1:
    data = Path(sys.argv[1]).read_bytes()
else:
    data = subprocess.check_output(["curl", "-fsSL", "--retry", "2", "--max-time", "45", url])
if hashlib.sha256(data).hexdigest() != digest:
    sys.exit("ETSI archive checksum mismatch")
target.mkdir(parents=True, exist_ok=True)
with zipfile.ZipFile(io.BytesIO(data)) as z:
    for name in z.namelist():
        path = Path(name.lower())
        if path.parent.as_posix() != "c-code" or path.suffix not in (".h", ".tab", ".c"):
            continue
        src = z.read(name).replace(b"\r\n", b"\n")
        src = re.sub(rb"\bround\b", b"etsi_round", src)
        if path.name == "source.h":
            src = b"#include <stdint.h>\n" + src
            src = src.replace(b"typedef short Word16;", b"typedef int16_t Word16;")
            src = src.replace(b"typedef long  Word32;", b"typedef int32_t Word32;")
        # Separate the encoder and decoder's global state in a single process.
        # The reference program expects two executables. Isolate gain memories.
        if path.name in ("scod_tet.c", "sub_sc_d.c"):
            start = src.rindex(b"extern Word16 last_ener_pit;") if path.name == "sub_sc_d.c" else 0
            src = src[:start] + src[start:].replace(b"last_ener_", b"tx_last_ener_")
        if path.name == "arrays.tab":
            src = re.sub(rb"(?m)^(?=(?:const )?Word16\s)", b"static ", src)
        if path.name in ("ccod_tet.c", "sub_cc.c"):
            src = b"#define Combination tx_Combination\n" + src
        (target / path.name).write_bytes(src)
