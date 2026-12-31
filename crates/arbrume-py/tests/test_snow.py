"""Snow through the Python API: the same plant, with its branches bent."""

import arbrume
import numpy as np
import pytest

SPRUCE = {"seed": 2, "age": 14, "quality": 0.3}


def test_snow_bends_the_branches_of_the_same_plant() -> None:
    bare = arbrume.generate("ascending_spruce_like", **SPRUCE)
    snowy = arbrume.generate("ascending_spruce_like", **SPRUCE, snow=20.0)
    assert np.array_equal(bare.skeleton.parents, snowy.skeleton.parents)
    assert np.array_equal(bare.skeleton.radii, snowy.skeleton.radii)
    lowered = bare.skeleton.positions[:, 1] - snowy.skeleton.positions[:, 1]
    assert lowered.mean() > 0.02
    trunk = bare.skeleton.chains == bare.skeleton.chains[0]
    assert np.array_equal(bare.skeleton.positions[trunk], snowy.skeleton.positions[trunk])
    assert snowy.metadata["snow"]["load"] == pytest.approx(20.0)
    assert "snow" not in bare.metadata


def test_no_load_is_the_plant_without_snow() -> None:
    bare = arbrume.generate("ascending_spruce_like", **SPRUCE)
    empty = arbrume.generate("ascending_spruce_like", **SPRUCE, snow={"load": 0.0})
    for ours, theirs in zip(bare.parts, empty.parts, strict=True):
        assert np.array_equal(ours.vertices, theirs.vertices)


def test_bad_snow_is_an_error() -> None:
    with pytest.raises(ValueError, match="load"):
        arbrume.generate("shrub", snow=-1.0)
    with pytest.raises(ValueError, match="depth"):
        arbrume.generate("shrub", snow={"depth": 1.0})
    with pytest.raises(TypeError, match="snow"):
        arbrume.generate("shrub", snow="much")
