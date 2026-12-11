"""Screenshots of the ecosystem viewer from its three views, with the installed Chrome.

Usage: uv run --with playwright tools/ecosystem_viewer/screenshots.py URL OUT_DIR

URL is a page of the running viewer with its tile query (without `view`); OUT_DIR gets
overview.png, edge.png and ground.png. Each is taken once the tiles near the camera are
loaded and the temporal antialiasing has converged (at once with `&taa=0`).
"""

import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

VIEWS = ("overview", "edge", "ground")


def main():
    url, out = sys.argv[1], Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    separator = "&" if "?" in url else "?"
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel="chrome", args=["--use-angle=d3d11"])
        page = browser.new_page(viewport={"width": 1600, "height": 1000})
        page.on("console", lambda message: print("console:", message.text))
        page.on("pageerror", lambda error: print("page error:", error))
        for view in VIEWS:
            page.goto(f"{url}{separator}view={view}")
            ready = "window.viewerReady === true && window.viewer.idle()"
            page.wait_for_function(ready, timeout=300_000)
            page.wait_for_timeout(1500)
            page.wait_for_function("window.viewer.converged()", timeout=60_000)
            page.screenshot(path=out / f"{view}.png")
            print(out / f"{view}.png")
        browser.close()


if __name__ == "__main__":
    main()
