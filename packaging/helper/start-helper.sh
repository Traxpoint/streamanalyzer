#!/bin/bash
# Startet den StreamAnalyzer-Helfer mit den mitgelieferten FFmpeg-Bibliotheken.
# Beispiel: ./start-helper.sh --allow-origin https://align-controller:8443
here="$(cd "$(dirname "$0")" && pwd)"
export LD_LIBRARY_PATH="$here/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$here/stream-analyzer" helper "$@"
