"""`fit_image`: mask inputs, screening, outputs and determinism."""

from pathlib import Path

import arbrume
import numpy as np
import pytest

FAST = {"seeds": 2, "budget": 24, "holdout": 2, "top": 1}


def conifer() -> np.ndarray:
    """A triangle standing on its base: a conifer seen from the side."""
    rows, cols = np.mgrid[0:90, 0:60]
    return (np.abs(cols - 30) <= rows / 3 + 1).astype(np.float32)


def test_fit_image_screens_and_fits_an_array() -> None:
    species = ["spruce_like", "sapling", "shrub"]
    result = arbrume.fit_image(conifer(), species, mask_kind="outline", **FAST)
    assert result["species"] == "spruce_like"
    assert result["ranking"][0]["label"] == "spruce_like"
    assert len(result["ranking"]) == 3
    assert len(result["fits"]) == 1
    assert result["sheet"].startswith(b"\x89PNG")
    assert isinstance(result["leaves"], bool)
    tree = arbrume.generate(result["toml"], seed=1, age=result["age"])
    assert tree.stats["triangles"] > 0
    again = arbrume.fit_image(conifer(), species, mask_kind="outline", threads=1, **FAST)
    assert again["toml"] == result["toml"]


def test_fit_image_reads_a_wood_array_and_a_height() -> None:
    mask = conifer()
    wood = np.zeros_like(mask)
    wood[70:, 28:33] = mask[70:, 28:33]
    result = arbrume.fit_image(mask, "spruce_like", wood=wood, height=12.0, **FAST)
    report = result["report"]
    assert report["after"]["train"]["wood"] > 0.0
    mean = report["after"]["mean_height_at_scale_1"]
    assert result["scale"] * mean == pytest.approx(12.0, rel=1e-4)


def test_fit_image_rejects_bad_inputs(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="covers no pixel"):
        arbrume.fit_image(np.zeros((8, 8)), "sapling", **FAST)
    with pytest.raises(ValueError, match="PNG"):
        path = tmp_path / "mask.png"
        path.write_bytes(b"not a png")
        arbrume.fit_image(path, "sapling", **FAST)
    with pytest.raises(TypeError, match="unknown keyword"):
        arbrume.fit_image(conifer(), "sapling", steps=3)
    with pytest.raises(ValueError, match="leaves"):
        arbrume.fit_image(conifer(), "sapling", leaves="maybe")
