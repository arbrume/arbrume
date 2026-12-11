"""Serve the ecosystem viewer for an output folder of `arbrume ecosystem --grow`.

Usage: uv run --with numpy tools/ecosystem_viewer/serve.py OUT_DIR [--port 8765] [--open]

The page is at http://127.0.0.1:PORT/. It asks for a square tile of the terrain
(`?x=..&z=..&size=..`, meters from the terrain origin); the server cuts the instances
(`forest_instances.bin`) and the heights (`terrain.f32`) of that tile, so that a landscape
of several kilometres is viewed one tile at a time.
"""

import argparse
import json
import webbrowser
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

import numpy as np

HERE = Path(__file__).resolve().parent
RECORD = np.dtype(
    [
        ("position", "<f4", 3),
        ("rotation", "<f4", 4),
        ("scale", "<f4"),
        ("species", "<u2"),
        ("variant", "<u2"),
        ("tint", "u1", 4),
    ]
)
HEADER_BYTES = 32


class Data:
    """The forest of an output folder, mapped once."""

    def __init__(self, out: Path):
        self.out = out
        table = out / "forest_instances.bin"
        count = int.from_bytes(table.read_bytes()[16:24], "little") if table.exists() else 0
        self.instances = np.memmap(table, RECORD, "r", HEADER_BYTES, (count,)) if count else None
        info = json.loads((out / "terrain.json").read_text())
        self.terrain = info
        columns, rows = info["columns"], info["rows"]
        self.heights = np.fromfile(out / info["heights"], "<f4").reshape(rows, columns)

    def tile_instances(self, x: float, z: float, size: float) -> bytes:
        """The records of the instances standing in the tile."""
        if self.instances is None:
            return b""
        ox, oz = self.terrain["origin"]
        p = self.instances["position"]
        inside = (p[:, 0] >= ox + x) & (p[:, 0] < ox + x + size)
        inside &= (p[:, 2] >= oz + z) & (p[:, 2] < oz + z + size)
        return self.instances[inside].tobytes()

    def tile_heights(self, x: float, z: float, size: float, step: float) -> bytes:
        """Heights of the tile every `step` meters, bilinear, row by row, as f32."""
        columns, rows = self.terrain["columns"], self.terrain["rows"]
        sx, sz = self.terrain["size"]
        n = int(size / step) + 1
        u = np.clip((x + np.arange(n) * step) / sx * (columns - 1), 0, columns - 1)
        v = np.clip((z + np.arange(n) * step) / sz * (rows - 1), 0, rows - 1)
        i0, j0 = np.floor(u).astype(int), np.floor(v).astype(int)
        i1, j1 = np.minimum(i0 + 1, columns - 1), np.minimum(j0 + 1, rows - 1)
        fu, fv = (u - i0)[None, :], (v - j0)[:, None]
        h = self.heights
        low = h[j0][:, i0] * (1 - fu) + h[j0][:, i1] * fu
        high = h[j1][:, i0] * (1 - fu) + h[j1][:, i1] * fu
        return (low * (1 - fv) + high * fv).astype("<f4").tobytes()


class Handler(SimpleHTTPRequestHandler):
    """Static files of the viewer and of the output folder, and the tile queries."""

    data: Data

    def do_GET(self):
        url = urlparse(self.path)
        numbers = ("x", "z", "size", "step")
        query = {k: float(v[0]) for k, v in parse_qs(url.query).items() if k in numbers}
        tile = (query.get("x", 0.0), query.get("z", 0.0), query.get("size", 200.0))
        if url.path == "/api/instances":
            self.send_bytes(self.data.tile_instances(*tile), "application/octet-stream")
        elif url.path == "/api/heights":
            body = self.data.tile_heights(*tile, query.get("step", 2.0))
            self.send_bytes(body, "application/octet-stream")
        elif url.path.startswith("/data/"):
            self.send_file(self.data.out / url.path.removeprefix("/data/"))
        else:
            name = url.path.strip("/") or "index.html"
            self.send_file(HERE / name)

    def send_file(self, path: Path):
        if not path.is_file():
            self.send_error(404)
            return
        kinds = {".html": "text/html", ".js": "text/javascript", ".json": "application/json"}
        self.send_bytes(path.read_bytes(), kinds.get(path.suffix, "application/octet-stream"))

    def send_bytes(self, body: bytes, kind: str):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path, help="output folder of arbrume ecosystem --grow")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--open", action="store_true", help="open the page in a browser")
    args = parser.parse_args()
    Handler.data = Data(args.out.resolve())
    server = ThreadingHTTPServer(("127.0.0.1", args.port), partial(Handler))
    url = f"http://127.0.0.1:{args.port}/"
    print(f"ecosystem viewer on {url}")
    if args.open:
        webbrowser.open(url)
    server.serve_forever()


if __name__ == "__main__":
    main()
