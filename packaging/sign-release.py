#!/usr/bin/env python3
"""Write and sign the checksums.txt asset for a fastify++ release.

    FASTIFYPP_UPDATE_KEY=/path/to/update-signing-key.hex \
        python packaging/sign-release.py dist/fastifypp-v0.1.2-....exe

The signing key is a 32-byte Ed25519 seed in hex. It stays outside the
repository; the matching public key is assets/update-public-key.hex, which is
compiled into the app and used here to verify the signature before the files
are left in place.

Writes checksums.txt and the raw 64-byte checksums.txt.sig beside the first
given file (or to --out). native-packages' `sign-release` publishes the same
two assets for fastframe-update.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import sys
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import (
    Ed25519PrivateKey,
    Ed25519PublicKey,
)
from cryptography.hazmat.primitives.serialization import (
    Encoding,
    NoEncryption,
    PrivateFormat,
    PublicFormat,
)

ROOT = Path(__file__).resolve().parent.parent
PUBLIC_KEY_FILE = ROOT / "assets" / "update-public-key.hex"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument(
        "--key",
        default=os.environ.get("FASTIFYPP_UPDATE_KEY"),
        help="path to the Ed25519 private key in hex (default: $FASTIFYPP_UPDATE_KEY)",
    )
    parser.add_argument("--out", type=Path, help="directory for the two assets")
    args = parser.parse_args()

    if not args.key:
        parser.error("set FASTIFYPP_UPDATE_KEY or pass --key")
    key_path = Path(args.key)
    seed = bytes.fromhex(key_path.read_text(encoding="ascii").strip())
    if len(seed) != 32:
        parser.error(f"{key_path}: expected a 32-byte Ed25519 seed in hex")
    private_key = Ed25519PrivateKey.from_private_bytes(seed)
    public_raw = private_key.public_key().public_bytes(
        Encoding.Raw, PublicFormat.Raw
    )
    trusted = bytes.fromhex(PUBLIC_KEY_FILE.read_text(encoding="ascii").strip())
    if public_raw != trusted:
        parser.error(
            "this signing key does not match assets/update-public-key.hex; "
            "the app would reject the release"
        )

    files = sorted(args.files, key=lambda path: path.name)
    for path in files:
        if not path.is_file():
            parser.error(f"missing release file: {path}")
    lines = []
    for path in files:
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        lines.append(f"{digest}  {path.name}")
    manifest = ("\n".join(lines) + "\n").encode("utf-8")
    signature = private_key.sign(manifest)
    Ed25519PublicKey.from_public_bytes(trusted).verify(signature, manifest)

    out = args.out or files[0].parent
    out.mkdir(parents=True, exist_ok=True)
    (out / "checksums.txt").write_bytes(manifest)
    (out / "checksums.txt.sig").write_bytes(signature)
    print(f"public key {public_raw.hex()}")
    print(manifest.decode("utf-8"), end="")
    print(f"signature {len(signature)} bytes in {out / 'checksums.txt.sig'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
