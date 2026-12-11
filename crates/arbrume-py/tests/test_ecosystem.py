"""arbrume.Ecosystem: a small scene on the processor backend, so that no GPU is needed.

Set ``ARBRUME_CLI`` to the path of the ``arbrume`` binary to also check that the files
written from Python equal those of ``arbrume ecosystem``.
"""

import csv
import json
import os
import subprocess
import threading
from pathlib import Path

import arbrume
import numpy as np
import pytest

SIDE = 100.0
YEARS = 30
PRESET = Path(__file__).resolve().parents[2] / "arbrume-ecosystem" / "data" / "example_species.json"


@pytest.fixture(scope="module")
def eco() -> arbrume.Ecosystem:
    """The example species over 100 m of hills after 30 years, shared by read-only tests."""
    eco = arbrume.Ecosystem("example", SIDE, backend="cpu")
    eco.simulate(YEARS)
    return eco


def test_scene_and_species(eco: arbrume.Ecosystem) -> None:
    assert eco.year == YEARS
    assert eco.device.startswith("processor")
    keys = [s["species"] for s in eco.species]
    assert keys == ["pioneer", "conifer", "shrub"]
    assert eco.species[0]["model"] == "birch_like"
    terrain = eco.terrain
    assert terrain["size"] == [SIDE, SIDE]
    columns, rows = terrain["samples"]
    assert terrain["heights"].shape == (rows, columns)
    assert terrain["heights"].dtype == np.float32
    assert terrain["heights"].min() >= 1200.0


def test_trees(eco: arbrume.Ecosystem) -> None:
    trees = eco.trees()
    n = len(trees)
    assert n > 50
    assert trees.positions.shape == (n, 3) and trees.positions.dtype == np.float32
    assert trees.cells.shape == (n, 2) and trees.cells.dtype == np.int32
    assert trees.species.dtype == np.uint16 and trees.species.max() < 3
    for name in ("heights", "yaws", "dbh", "ages", "carbon"):
        assert getattr(trees, name).shape == (n,)
    assert np.all(trees.heights > 0.0)
    assert np.all(np.abs(trees.yaws) <= np.pi)
    x, _, z = trees.positions.T
    assert np.all((x >= 0.0) & (x <= SIDE) & (z >= 0.0) & (z <= SIDE))
    cx, cy = trees.cells.T
    assert np.all(np.abs(x - (2.0 * cx + 1.0)) <= 1.0)
    assert np.all(np.abs(z - (2.0 * cy + 1.0)) <= 1.0)
    tall = eco.trees(min_height=8.0)
    assert len(tall) == int(np.sum(trees.heights >= 8.0))


def test_maps_agree_with_trees(eco: arbrume.Ecosystem) -> None:
    maps = eco.maps()
    trees = eco.trees()
    cells = int(SIDE // 2)
    assert maps.species.shape == (cells, cells) and maps.species.dtype == np.uint8
    for name in ("height", "age", "carbon", "light"):
        assert getattr(maps, name).shape == (cells, cells)
    assert maps.canopy.shape == (cells // 5, cells // 5, 2)
    assert maps.regeneration.shape == (3, cells, cells)
    assert maps.seed_probability.shape[0] == 3
    assert maps.resources.shape == (12, cells, cells)
    assert maps.keys()[0] == "species"
    assert int(np.sum(maps.species != 255)) == len(trees)
    cx, cy = trees.cells.T
    assert np.array_equal(maps.species[cy, cx], trees.species)
    assert np.allclose(maps.height[cy, cx], trees.heights)
    assert np.all(maps.height[maps.species == 255] == 0.0)
    assert np.all((maps.light >= 0.0) & (maps.light <= 1.0))
    assert 0.0 < maps.canopy[..., 0].max() <= trees.heights.max()


def test_arrays_are_read_only_views(eco: arbrume.Ecosystem) -> None:
    trees = eco.trees()
    positions = trees.positions
    assert not positions.flags.writeable and positions.flags.c_contiguous
    assert np.shares_memory(positions, trees.positions)
    assert isinstance(positions.base.obj, arbrume.Buffer)
    regeneration = eco.maps().buffer("regeneration")
    assert len(regeneration.shape) == 3 and regeneration.format == "f"
    assert memoryview(regeneration).shape == tuple(regeneration.shape)
    with pytest.raises(KeyError):
        trees.buffer("bogus")
    del trees
    assert positions.sum() > 0.0


def test_steps_and_threads_do_not_change_the_result() -> None:
    whole = arbrume.Ecosystem("example", SIDE, backend="cpu", threads=1)
    whole.simulate(YEARS)
    steps = arbrume.Ecosystem(PRESET, SIDE, backend="cpu", threads=3)
    for _ in range(YEARS // 10):
        steps.simulate(10)
    assert steps.year == YEARS
    a, b = whole.trees(), steps.trees()
    for name in ("species", "positions", "heights", "carbon"):
        assert getattr(a, name).tobytes() == getattr(b, name).tobytes()
    assert whole.maps().regeneration.tobytes() == steps.maps().regeneration.tobytes()


def test_threads_read_while_another_simulates() -> None:
    eco = arbrume.Ecosystem("example", SIDE, backend="cpu", threads=2)
    done = threading.Event()
    years = []

    def read() -> None:
        while not done.is_set():
            years.append(eco.year)

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    worker = threading.Thread(target=eco.simulate, args=(YEARS,), daemon=True)
    worker.start()
    worker.join(timeout=120)
    done.set()
    reader.join(timeout=120)
    assert not worker.is_alive() and not reader.is_alive()
    assert eco.year == YEARS
    assert years and set(years) <= {0, YEARS}


def test_json_text_and_models() -> None:
    text = PRESET.read_text(encoding="utf-8")
    eco = arbrume.Ecosystem(text, 40.0, backend="cpu", models={"shrub": "hedge_shrub"})
    assert eco.species[2]["model"] == "hedge_shrub"
    assert eco.year == 0 and len(eco.trees()) == 0


def test_errors() -> None:
    with pytest.raises(ValueError, match="backend"):
        arbrume.Ecosystem("example", SIDE, backend="tpu")
    with pytest.raises(ValueError, match="no species"):
        arbrume.Ecosystem("example", SIDE, backend="cpu", models={"oak": "broadleaf"})
    with pytest.raises(ValueError, match="20 m"):
        arbrume.Ecosystem("example", 10.0, backend="cpu")
    with pytest.raises(ValueError, match="heightmap"):
        arbrume.Ecosystem("example", {"size": [10.0, 10.0]}, backend="cpu")
    with pytest.raises(TypeError):
        arbrume.Ecosystem("example", [1, 2], backend="cpu")
    with pytest.raises(ValueError, match="species preset"):
        arbrume.Ecosystem("{}", SIDE, backend="cpu")
    with pytest.raises(RuntimeError):
        arbrume.Ecosystem("no_such_preset.json", SIDE, backend="cpu")


def test_write(eco: arbrume.Ecosystem, tmp_path: Path) -> None:
    eco.write(tmp_path, min_height=6.0, variants=2)
    manifest = json.loads((tmp_path / "ecosystem.json").read_text())
    assert manifest["years"] == YEARS and manifest["variants"] == 2
    with open(tmp_path / "trees.csv", newline="") as file:
        rows = list(csv.DictReader(file))
    assert len(rows) == len(eco.trees(min_height=6.0))
    for name in ("instances.bin", "instances.csv", "terrain.json", "terrain.f32"):
        assert (tmp_path / name).is_file()


def test_grow(tmp_path: Path) -> None:
    eco = arbrume.Ecosystem("example", 60.0, backend="cpu")
    eco.simulate(YEARS)
    trees = eco.trees()
    with pytest.raises(TypeError, match="bogus"):
        eco.grow(bogus=1)
    forest = eco.grow(tmp_path, lods=1, impostor=False, quality=0.3, age_bands=2, vigor_bands=1)
    assert isinstance(forest, arbrume.Forest)
    assert len(forest.instances) == len(trees)
    report = forest.report
    assert report["groups"] == len(forest.names) == len(forest.library)
    assert report["unique_meshes"] == sum(len(variants) for variants in forest.library)
    assert all(isinstance(v["levels"][0], arbrume.Tree) for s in forest.library for v in s)
    assert np.allclose(forest.positions, trees.positions)
    assert (tmp_path / "forest.json").is_file()
    index = json.loads((tmp_path / "forest_tiles.json").read_text())
    assert index["tile_size"] == 256.0 and index["trees"] == len(trees)
    assert not (tmp_path / "forest_instanced.glb").exists()


def test_grow_tiles_and_whole_files(tmp_path: Path) -> None:
    eco = arbrume.Ecosystem("example", 60.0, backend="cpu")
    eco.simulate(YEARS)
    with pytest.raises(ValueError, match="tile side"):
        eco.grow(tile=0.5)
    options = {"lods": 1, "impostor": False, "quality": 0.3, "age_bands": 1, "vigor_bands": 1}
    eco.grow(tmp_path, tile=20.0, whole_files=True, **options)
    index = json.loads((tmp_path / "forest_tiles.json").read_text())
    assert index["tile_size"] == 20.0 and (index["columns"], index["rows"]) == (3, 3)
    assert sum(t["trees"] for t in index["tiles"]) == len(eco.trees())
    for name in ("forest_instanced.glb", "forest_instances.bin", "forest_instances.csv"):
        assert (tmp_path / name).is_file()


def test_grow_saplings_by_light() -> None:
    eco = arbrume.Ecosystem("example", 60.0, backend="cpu")
    eco.simulate(YEARS)
    options = dict(lods=1, impostor=False, quality=0.3, age_bands=1, vigor_bands=1)
    options.update(saplings=True, sapling_bands=1)
    groups = {}
    for bands in (0, 2):
        forest = eco.grow(**options, sapling_light_bands=bands)
        report = forest.report
        groups[bands] = report["sapling_groups"]
        assert report["groups"] + report["sapling_groups"] == len(forest.library)
    assert groups[0] <= groups[2] <= 2 * groups[0]


@pytest.mark.skipif("ARBRUME_CLI" not in os.environ, reason="ARBRUME_CLI is not set")
def test_files_equal_the_command_line(eco: arbrume.Ecosystem, tmp_path: Path) -> None:
    cli, py = tmp_path / "cli", tmp_path / "py"
    command = [os.environ["ARBRUME_CLI"], "ecosystem", "--species", str(PRESET)]
    command += ["--hills", str(SIDE), "--years", str(YEARS), "--backend", "cpu"]
    subprocess.run([*command, "--out", str(cli)], check=True, capture_output=True)
    eco.write(py)
    for name in ("trees.csv", "instances.bin", "ecosystem.json", "terrain.f32"):
        assert (py / name).read_bytes() == (cli / name).read_bytes(), name
