#!/usr/bin/env python3
"""Ravenglass's icon: a narrow facet beside a large one, a change and its file.

    python3 icon/cut.py ../islands

The cut is made by the shared `icon/cut.py` of Islands, whose folder is
given; `Ravenglass.icns` for the app is made from it with a browser and
`iconutil`, see README.
"""
import runpy, sys
from pathlib import Path

islands = Path(sys.argv[1] if len(sys.argv) > 1 else "../islands").resolve()
source = (islands / "icon/cut.py").read_text()
# Only its functions: running it would write over its own icons.
space = {"__file__": str(islands / "icon/cut.py"), "__name__": "cut"}
exec(compile(source.split("for name, (centre")[0], "cut.py", "exec"), space)

# A bar at the side, and the file it stands by, cut once where the change is.
CUT = ((.31, .57), [(.31, 0), (1, .40), (.31, 1)], ["indigo", "violet", "teal"])
for full in (False, True):
    out = Path(__file__).parent / f"ravenglass{'-full' if full else ''}.svg"
    out.write_text(space["cut"](*CUT, full))
    print(out.name)
