"""Snapshot of plants generated through the Python API without surroundings.

One line per case: the species, the seed and a hash of the exact float32 bits of the
vertex positions of every mesh part. Those bits are the same for every thread count and on
every platform, so one golden file, ``surroundings_golden.txt``, serves them all. With
``ARBRUME_REGOLD=1`` the test writes that file instead of comparing with it.
"""

import hashlib
import os
from pathlib import Path

import arbrume
import pytest

SPECIES = ("shrub", "envelope_tree", "hedge_shrub")
SEEDS = (1, 2)
AGE = 6
GOLDEN = Path(__file__).parent / "fixtures" / "surroundings_golden.txt"


def _line(species: str, seed: int) -> str:
    """The golden line of one plant."""
    tree = arbrume.generate(species, seed=seed, age=AGE, quality=0.5)
    digest = hashlib.sha256()
    for part in tree.parts:
        digest.update(part.kind.encode())
        digest.update(part.vertices.astype("<f4").tobytes())
    return f"{species} seed={seed} {digest.hexdigest()}"


def test_plants_match_the_snapshot() -> None:
    lines = [_line(species, seed) for species in SPECIES for seed in SEEDS]
    text = "\n".join(lines) + "\n"
    if os.environ.get("ARBRUME_REGOLD") == "1":
        GOLDEN.parent.mkdir(exist_ok=True)
        GOLDEN.write_text(text, encoding="utf-8")
    if not GOLDEN.exists():
        pytest.fail(f"no golden file {GOLDEN}: run this test with ARBRUME_REGOLD=1, then commit it")
    assert GOLDEN.read_text(encoding="utf-8") == text
