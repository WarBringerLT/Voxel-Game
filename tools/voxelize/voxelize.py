#!/usr/bin/env python3
"""Entry point: python tools/voxelize/voxelize.py MESH.obj -o MODEL.vmodel"""

import sys

from voxelize_lib.cli import main

if __name__ == "__main__":
    sys.exit(main())
