#!/bin/bash
# Entfernt StreamAnalyzer (Programm, Native Messaging, Erweiterungsordner). Aufruf mit sudo.
# Persönliche Einstellungen (~/.config/stream-analyzer) bleiben erhalten.
set -e
[ "$(id -u)" = 0 ] || { echo "Bitte mit sudo aufrufen: sudo \"$0\""; exit 1; }
nmh=de.traxpoint.streamanalyzer.json
rm -f "/Library/Google/Chrome/NativeMessagingHosts/$nmh" \
      "/Library/Microsoft/Edge/NativeMessagingHosts/$nmh" \
      "/Library/Application Support/Chromium/NativeMessagingHosts/$nmh" \
      "/Library/Application Support/Mozilla/NativeMessagingHosts/$nmh" \
      /usr/local/bin/stream-analyzer
rm -rf /usr/local/lib/stream-analyzer "/Library/Application Support/StreamAnalyzer"
pkgutil --forget de.traxpoint.streamanalyzer >/dev/null 2>&1 || true
echo "StreamAnalyzer wurde entfernt."
