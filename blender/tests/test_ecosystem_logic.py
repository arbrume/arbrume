"""The ecosystem trees of the wheel in Blender's frame, without Blender.

``docs/python.md`` places each tree of ``arbrume.Ecosystem.trees()`` in Blender at
``y_up_to_z_up(positions)``, turned by ``yaws`` about Blender's Z axis. This checks that
placement against the instance table the same ecosystem writes, read through the
forest helpers of the extension.
"""

from pathlib import Path

import arbrume
import numpy as np
from logic import forest
from logic.meshdata import y_up_to_z_up

HEADER_BYTES = 32


def test_trees_match_the_written_instances(tmp_path: Path) -> None:
    eco = arbrume.Ecosystem("example", 60.0, backend="cpu")
    eco.simulate(25)
    trees = eco.trees()
    assert len(trees) > 0
    eco.write(tmp_path)
    data = (tmp_path / "instances.bin").read_bytes()[HEADER_BYTES:]
    table = np.frombuffer(data, dtype=arbrume.INSTANCE_DTYPE)
    assert len(table) == len(trees)
    assert np.allclose(y_up_to_z_up(table["position"]), y_up_to_z_up(trees.positions))
    blender = forest.blender_quaternions(table["rotation"])
    half = trees.yaws / 2.0
    about_z = np.stack([np.cos(half), np.zeros_like(half), np.zeros_like(half), np.sin(half)], 1)
    assert np.allclose(blender, about_z, atol=1e-5)
    heights = table["scale"] * np.array([s["model_height"] for s in eco.species])[trees.species]
    assert np.allclose(heights, trees.heights, rtol=1e-4)
