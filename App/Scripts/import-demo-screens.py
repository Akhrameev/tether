#!/usr/bin/env python3
"""Turns screenshots of Lakeside into the pictures and layouts the demo's devices show.

    App/Scripts/import-demo-screens.py <shots folder> [out folder, default App/DemoScreens]

The shots folder holds, for each kind of device, a PNG of Lakeside's listing screen taken on a
simulator or emulator made for it, and beside it what Tether's `describe_ui` returned for that
screen, as JSON:

    <device>-<appearance>-listing.png        e.g. iphone-dark-listing.png
    <device>-<appearance>-listing.json
    <device>-<appearance>-listing-landscape.png   (optional, the device held sideways)

<device> is one of iphone, ipad, duo-cover, duo-inner, pixel, watch, and <appearance> light or
dark. For each one found this writes:

    lakeside-<device>[-landscape]-<appearance>.heic   two pixels to a point, compressed
    lakeside-<device>.json                            size in points, scale, elements

The elements are the screen's top-level accessibility elements (the children of the app's node,
or of an unlabelled container such as a scroll view),
read from the light shot's JSON, or the dark one's when there is no light one. Lakeside's title
is marked as a heading, as its README describes it. Needs macOS's `sips`.
"""

import json
import subprocess
import sys
from pathlib import Path

DEVICES = ["iphone", "ipad", "duo-cover", "duo-inner", "pixel", "watch"]
APPEARANCES = ["light", "dark"]
# Pixels per point in the bundled pictures: enough for the mirror at any size the window gives
# it, at about a ninth of a 3x screenshot's pixels.
PICTURE_SCALE = 2
HEIC_QUALITY = 55
HEADINGS = {"listing_title"}


def describe(path):
    data = json.loads(path.read_text())
    return data.get("data", data)


def layout(described, png_width):
    nodes = described["nodes"]
    root = next(node for node in nodes if node.get("parentIndex") is None)
    size = described.get("viewport") or root["rect"]
    width, height = size["width"], size["height"]
    children = {}
    for node in nodes:
        children.setdefault(node.get("parentIndex"), []).append(node)

    def top_level(parent):
        # An unlabelled container (a scroll view holding the details) stands for its children.
        for node in children.get(parent["index"], []):
            if not node.get("label") and not node.get("identifier") and children.get(node["index"]):
                yield from top_level(node)
            else:
                yield node

    elements = []
    for node in top_level(root):
        rect = node["rect"]
        element = {"role": node["type"]}
        for key in ("label", "value", "identifier"):
            if node.get(key):
                element[key] = node[key]
        element["frame"] = [round(rect[k], 2) for k in ("x", "y", "width", "height")]
        traits = list(node.get("traits") or [])
        if node.get("identifier") in HEADINGS and "header" not in traits:
            traits.append("header")
        if traits:
            element["traits"] = traits
        elements.append(element)
    # The screen's own pixels per point, as the device has it (2.625 on a Pixel).
    scale = round(png_width / width, 3)
    return {"size": [round(width, 2), round(height, 2)], "scale": scale, "elements": elements}


def dumps(result):
    """The layout with one element to a line, so a change shows as one line in a diff."""
    compact = lambda value: json.dumps(value, ensure_ascii=False, separators=(", ", ": "))
    elements = ",\n".join(f"  {compact(element)}" for element in result["elements"])
    return (
        f'{{\n "size": {compact(result["size"])},\n "scale": {compact(result["scale"])},\n'
        f' "elements": [\n{elements}\n ]\n}}\n'
    )


def pixel_width(png):
    output = subprocess.run(["sips", "-g", "pixelWidth", str(png)], capture_output=True, text=True, check=True)
    return int(output.stdout.split()[-1])


def picture(png, heic, points_wide):
    width = round(points_wide * PICTURE_SCALE)
    subprocess.run(
        ["sips", "-s", "format", "heic", "-s", "formatOptions", str(HEIC_QUALITY), "--resampleWidth", str(width),
         str(png), "--out", str(heic)],
        capture_output=True, check=True)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    shots = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).resolve().parent.parent / "DemoScreens"
    out.mkdir(parents=True, exist_ok=True)
    for device in DEVICES:
        found = [a for a in APPEARANCES if (shots / f"{device}-{a}-listing.png").exists()]
        if not found:
            print(f"{device}: no shots", file=sys.stderr)
            continue
        source = next((shots / f"{device}-{a}-listing.json" for a in found if (shots / f"{device}-{a}-listing.json").exists()), None)
        if source is None:
            print(f"{device}: no describe_ui JSON", file=sys.stderr)
            continue
        described = describe(source)
        result = layout(described, pixel_width(shots / f"{device}-{found[0]}-listing.png"))
        (out / f"lakeside-{device}.json").write_text(dumps(result))
        width = result["size"][0]
        for appearance in found:
            picture(shots / f"{device}-{appearance}-listing.png", out / f"lakeside-{device}-{appearance}.heic", width)
            landscape = shots / f"{device}-{appearance}-listing-landscape.png"
            if landscape.exists():
                picture(landscape, out / f"lakeside-{device}-landscape-{appearance}.heic", result["size"][1])
        print(f"{device}: {', '.join(found)}, {len(result['elements'])} elements")


if __name__ == "__main__":
    main()
