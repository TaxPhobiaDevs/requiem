#!/bin/sh
# Make every icon in crates/app/assets from the mark's SVGs: see icons.py.
# Needs uv (https://docs.astral.sh/uv), on Windows (in Git Bash), macOS or
# Linux. It fetches what the script uses by itself; nothing is added to the app.
set -e
exec uv run --script "$(dirname "$0")/icons.py"
