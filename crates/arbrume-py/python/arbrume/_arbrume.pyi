"""Type stubs of the Rust extension module ``arbrume._arbrume``."""

import os
from collections.abc import Iterable, Sequence
from typing import TYPE_CHECKING, Any, Literal, final

import numpy as np
import numpy.typing as npt

if TYPE_CHECKING:
    from arbrume.forest import Forest

__version__: str
ORGAN_KINDS: tuple[str, ...]

_Species = str | os.PathLike[str]
_Float32 = npt.NDArray[np.float32]
_Surroundings = dict[str, Any] | str | os.PathLike[str]
_Water = float | dict[str, Any]
_Snow = float | dict[str, float]
_Guides = dict[str, Any] | str | os.PathLike[str]
_Soil = dict[str, Any] | str | os.PathLike[str]
_Roots = bool | Literal["tap", "heart", "plate", "fibrous"] | dict[str, Any]

def generate(
    species: _Species,
    seed: int = 0,
    age: int | None = None,
    *,
    scale: float = 1.0,
    quality: float = 1.0,
    leaves: bool = True,
    textures: bool = False,
    junctions: Literal["tier-a", "tier-b"] = "tier-a",
    surroundings: _Surroundings | None = None,
    water: _Water | None = None,
    guides: _Guides | None = None,
    roots: _Roots | None = None,
    soil: _Soil | None = None,
    snow: _Snow | None = None,
    overrides: dict[str, Any] | None = None,
    **dotted_overrides: Any,
) -> Tree:
    """Generate one tree from a preset, a species file, a pack species or TOML text."""

def generate_many(
    species: _Species | Sequence[dict[str, Any]],
    seeds: Iterable[int] | None = None,
    age: int | None = None,
    *,
    threads: int | None = None,
    scale: float = 1.0,
    quality: float = 1.0,
    leaves: bool = True,
    textures: bool = False,
    junctions: Literal["tier-a", "tier-b"] = "tier-a",
    surroundings: _Surroundings | None = None,
    water: _Water | None = None,
    guides: _Guides | None = None,
    roots: _Roots | None = None,
    soil: _Soil | None = None,
    snow: _Snow | None = None,
    overrides: dict[str, Any] | None = None,
    **dotted_overrides: Any,
) -> list[Tree]:
    """Generate many trees in parallel without the GIL, results in input order."""

def generate_stand(
    plants: Sequence[dict[str, Any]],
    age: int | None = None,
    *,
    threads: int | None = None,
    scale: float = 1.0,
    quality: float = 1.0,
    leaves: bool = True,
    textures: bool = False,
    junctions: Literal["tier-a", "tier-b"] = "tier-a",
    surroundings: _Surroundings | None = None,
    water: _Water | None = None,
    snow: _Snow | None = None,
    overrides: dict[str, Any] | None = None,
    **dotted_overrides: Any,
) -> list[Tree]:
    """Generate trees grown together (each dict has a ``position``, optionally a
    ``target_height``), in input order."""

def forest_build(
    config: dict[str, Any] | str,
    *,
    grow: bool = True,
    base: str | None = None,
    out: str | None = None,
    threads: int | None = None,
) -> dict[str, Any]:
    """Place (and grow) a forest; raw records and lists, see ``arbrume.forest``."""

def size_curve(
    species: _Species,
    ages: Sequence[int],
    seed: int = 0,
    *,
    scale: float = 1.0,
    quality: float = 1.0,
    leaves: bool = True,
    textures: bool = False,
    surroundings: _Surroundings | None = None,
    snow: _Snow | None = None,
    overrides: dict[str, Any] | None = None,
    **dotted_overrides: Any,
) -> list[dict[str, Any]]:
    """Height, width, spread and crown base at each age, grown without meshing."""

def preset_info(name: str) -> dict[str, Any]:
    """Ages, scales and the sizes of a preset at both ends of its range."""

def growth_frames(
    species: _Species,
    seed: int = 0,
    age: int | None = None,
    frames: int = 10,
    *,
    scale: float = 1.0,
    quality: float = 1.0,
    leaves: bool = True,
    textures: bool = False,
    junctions: Literal["tier-a", "tier-b"] = "tier-a",
    surroundings: _Surroundings | None = None,
    water: _Water | None = None,
    guides: _Guides | None = None,
    roots: _Roots | None = None,
    soil: _Soil | None = None,
    snow: _Snow | None = None,
    overrides: dict[str, Any] | None = None,
    **dotted_overrides: Any,
) -> list[Tree]:
    """Grow one plant once and mesh it at ``frames`` ages, the last its full age."""

def voxel_mask(
    origin: tuple[float, float, float],
    cell: float,
    shape: tuple[int, int, int],
    mask: npt.ArrayLike,
) -> VoxelMask:
    """A voxel volume: voxel ``[x, y, z]`` is filled where ``mask[x, y, z]`` is true."""

@final
class VoxelMask:
    """A volume given as a grid of filled and empty cubic voxels (meters, Y up)."""

    @property
    def origin(self) -> tuple[float, float, float]: ...
    @property
    def cell(self) -> float: ...
    @property
    def shape(self) -> tuple[int, int, int]: ...
    @property
    def filled(self) -> int: ...
    @property
    def bounds(self) -> tuple[tuple[float, float, float], tuple[float, float, float]]: ...
    def contains(self, point: tuple[float, float, float]) -> bool: ...

def presets() -> list[str]:
    """Names of the built-in species presets."""

def preset_toml(name: str) -> str:
    """TOML text of a built-in preset."""

def plant_seed(seed: int, index: int) -> int:
    """Seed of plant ``index`` of a dataset with base seed ``seed``."""

def load_pack(path: str | os.PathLike[str]) -> dict[str, Any]:
    """Open a pack directory or ``.arbpack`` file and keep it for ``generate``."""

def packs(dir: str | os.PathLike[str] | None = None) -> list[dict[str, Any]]:
    """Installed packs, then packs loaded with ``load_pack``, as dicts."""

def install_pack(
    path: str | os.PathLike[str], dir: str | os.PathLike[str] | None = None
) -> dict[str, Any]:
    """Validate a pack and install it into the user pack directory or ``dir``."""

def remove_pack(id: str, dir: str | os.PathLike[str] | None = None) -> None:
    """Remove an installed pack."""

def distance(
    a: Tree | str | os.PathLike[str] | dict[str, Any],
    b: Tree | str | os.PathLike[str] | dict[str, Any],
    *,
    min_radius: float = 0.0,
    step: float | None = None,
    smooth: int = 0,
    up: Literal["y", "z"] = "y",
) -> dict[str, float]:
    """Distance between two tree skeletons: its terms and their weighted ``total``."""

def fit(
    target: Tree | str | os.PathLike[str] | dict[str, Any],
    species: _Species,
    *,
    params: Sequence[str] | None = None,
    seeds: int = 4,
    budget: int = 1200,
    seed: int = 0,
    holdout: int = 16,
    max_factor: float = 3.0,
    min_radius: float = 0.0,
    step: float | None = None,
    smooth: int = 0,
    up: Literal["y", "z"] = "y",
    checkpoint: str | os.PathLike[str] | None = None,
    resume: bool = False,
    threads: int | None = None,
) -> dict[str, Any]:
    """Fit species parameters to a target skeleton: ``toml``, ``age``, ``scale``,
    ``factors`` and ``report``."""

def fit_image(
    mask: str | os.PathLike[str] | Sequence[Sequence[float]] | Any,
    species: _Species | Sequence[_Species] | None = None,
    *,
    wood: Sequence[Sequence[float]] | Any | None = None,
    top: int = 3,
    leaves: Literal["auto", "on", "off"] = "auto",
    mask_kind: Literal["fine", "outline"] = "fine",
    elevation: float = 0.0,
    height: float | None = None,
    params: Sequence[str] | None = None,
    seeds: int = 4,
    budget: int = 600,
    seed: int = 0,
    holdout: int = 16,
    max_factor: float = 1.5,
    quality: float = 1.0,
    threads: int | None = None,
) -> dict[str, Any]:
    """Fit a species to the mask of a plant in an image: ``toml``, ``species``,
    ``age``, ``scale``, ``leaves``, ``factors``, ``report``, ``ranking``, ``fits`` and
    ``sheet``."""

def packs_dir() -> str:
    """The user pack directory."""

@final
class Buffer:
    """Read-only buffer-protocol view of one array of a tree or of an ecosystem."""

    @property
    def shape(self) -> list[int]: ...
    @property
    def format(self) -> str: ...
    def __len__(self) -> int: ...
    def __buffer__(self, flags: int, /) -> memoryview: ...

@final
class MeshPart:
    """One drawable part of a tree mesh: buffers and a material."""

    @property
    def kind(self) -> str: ...
    @property
    def material(self) -> dict[str, Any]: ...
    @property
    def vertices(self) -> _Float32: ...
    @property
    def normals(self) -> _Float32: ...
    @property
    def uvs(self) -> _Float32: ...
    @property
    def colors(self) -> _Float32: ...
    @property
    def indices(self) -> npt.NDArray[np.uint32]: ...
    @property
    def vertex_count(self) -> int: ...
    @property
    def triangle_count(self) -> int: ...
    def buffer(
        self, name: Literal["vertices", "normals", "uvs", "colors", "indices"]
    ) -> Buffer: ...

@final
class Skeleton:
    """One row per node (metamer) of the plant graph, parents before children."""

    @property
    def positions(self) -> _Float32: ...
    @property
    def radii(self) -> _Float32: ...
    @property
    def parents(self) -> npt.NDArray[np.int32]: ...
    @property
    def orders(self) -> npt.NDArray[np.uint8]: ...
    @property
    def births(self) -> npt.NDArray[np.uint16]: ...
    @property
    def chains(self) -> npt.NDArray[np.int32]: ...
    @property
    def shed(self) -> npt.NDArray[np.bool_]: ...
    def buffer(self, name: str) -> Buffer: ...
    def __len__(self) -> int: ...

@final
class Organs:
    """One row per organ site (leaf, twig, flower, fruit)."""

    @property
    def nodes(self) -> npt.NDArray[np.int32]: ...
    @property
    def kinds(self) -> npt.NDArray[np.uint8]: ...
    @property
    def directions(self) -> _Float32: ...
    @property
    def normals(self) -> _Float32: ...
    @property
    def scales(self) -> _Float32: ...
    @property
    def births(self) -> npt.NDArray[np.uint16]: ...
    def buffer(self, name: str) -> Buffer: ...
    def __len__(self) -> int: ...

@final
class Tree:
    """A generated tree: mesh parts, skeleton, organ sites, statistics and metadata."""

    @property
    def parts(self) -> list[MeshPart]: ...
    @property
    def skeleton(self) -> Skeleton: ...
    @property
    def organs(self) -> Organs: ...
    @property
    def stats(self) -> dict[str, Any]: ...
    @property
    def metadata(self) -> dict[str, Any]: ...
    @property
    def guides(self) -> dict[str, Any] | None: ...
    @property
    def seed(self) -> int: ...
    @property
    def age(self) -> int: ...
    @property
    def max_cycle(self) -> int | None: ...
    @property
    def scale(self) -> float: ...
    @property
    def species_name(self) -> str: ...
    def to_glb(
        self, name: str = "tree", extras: dict[str, Any] | None = None, leaves: bool = True
    ) -> bytes: ...
    def save_glb(
        self,
        path: str | os.PathLike[str],
        name: str | None = None,
        extras: dict[str, Any] | None = None,
        leaves: bool = True,
    ) -> None: ...

_Terrain = float | dict[str, Any] | str | os.PathLike[str]

@final
class EcosystemMaps:
    """The grids of an ecosystem at one year; 2 m grids are ``(rows, columns)``."""

    @property
    def species(self) -> npt.NDArray[np.uint8]: ...
    @property
    def height(self) -> _Float32: ...
    @property
    def age(self) -> _Float32: ...
    @property
    def carbon(self) -> _Float32: ...
    @property
    def light(self) -> _Float32: ...
    @property
    def canopy(self) -> _Float32: ...
    @property
    def regeneration(self) -> _Float32: ...
    @property
    def seed_probability(self) -> _Float32: ...
    @property
    def resources(self) -> _Float32: ...
    def buffer(self, name: str) -> Buffer: ...
    def keys(self) -> list[str]: ...

@final
class EcosystemTrees:
    """The mature trees of an ecosystem at one year, one row per tree."""

    @property
    def species(self) -> npt.NDArray[np.uint16]: ...
    @property
    def positions(self) -> _Float32: ...
    @property
    def yaws(self) -> _Float32: ...
    @property
    def heights(self) -> _Float32: ...
    @property
    def dbh(self) -> _Float32: ...
    @property
    def ages(self) -> _Float32: ...
    @property
    def carbon(self) -> _Float32: ...
    @property
    def cells(self) -> npt.NDArray[np.int32]: ...
    def buffer(self, name: str) -> Buffer: ...
    def __len__(self) -> int: ...

@final
class Ecosystem:
    """Forest succession over a terrain, on the processor or the graphics card."""

    def __init__(
        self,
        species: str | os.PathLike[str],
        terrain: _Terrain,
        *,
        latitude: float = 45.0,
        lips: str | os.PathLike[str] | None = None,
        models: dict[str, str] | None = None,
        backend: Literal["auto", "gpu", "cpu"] = "auto",
        threads: int | None = None,
    ) -> None:
        """Load a species preset and a terrain and start a simulation at year 0."""

    def simulate(self, years: int) -> None:
        """Simulate ``years`` more years without the GIL."""

    @property
    def year(self) -> int: ...
    @property
    def device(self) -> str: ...
    @property
    def species(self) -> list[dict[str, Any]]: ...
    @property
    def terrain(self) -> dict[str, Any]: ...
    def maps(self) -> EcosystemMaps:
        """The grids of the current year."""

    def trees(self, *, min_height: float = 0.0) -> EcosystemTrees:
        """The mature trees of the current year at least ``min_height`` meters tall."""

    def write(
        self, out: str | os.PathLike[str], *, min_height: float = 0.0, variants: int = 1
    ) -> None:
        """Write ``trees.csv``, the instance tables, ``ecosystem.json`` and the terrain."""

    def grow(
        self,
        out: str | os.PathLike[str] | None = None,
        *,
        min_height: float = 0.0,
        variants: int = 1,
        age_bands: int = 4,
        vigor_bands: int = 2,
        stand_radius: float = 6.0,
        quality: float = 1.0,
        lods: int = 3,
        impostor: bool = True,
        saplings: bool = False,
        sapling_bands: int = 3,
        sapling_light_bands: int = 2,
        tile: float = 256.0,
        whole_files: bool = False,
    ) -> Forest:
        """Group and grow the trees into a forest; write its files into ``out``."""
