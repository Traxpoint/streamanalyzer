#!/bin/bash
# Richtet den Helfer für die StreamAnalyzer-Browser-Erweiterung ein (Chrome, Edge, Chromium,
# Brave, Vivaldi, Firefox). Danach kann die Erweiterung den Helfer selbst starten.
# Entfernen: ./install-browser.sh --uninstall
here="$(cd "$(dirname "$0")" && pwd)"
export LD_LIBRARY_PATH="$here/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$here/stream-analyzer" native-install "$@"
