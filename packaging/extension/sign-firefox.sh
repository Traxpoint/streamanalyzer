#!/bin/bash
# Lässt die Firefox-Erweiterung von Mozilla signieren (AMO, „nicht gelistet“) und legt die .xpi ab.
# Aufruf: WEB_EXT_API_KEY=… WEB_EXT_API_SECRET=… sign-firefox.sh <ausgabeordner>
#   Zugangsdaten: https://addons.mozilla.org/developers/addon/api/key/
# Ergebnis: stream-analyzer-extension-<v>-firefox.xpi (+ .sha256)
#
# Mozilla nimmt jede Version nur einmal an. Ist die Version schon eingereicht, wird sie nicht erneut
# hochgeladen, sondern die signierte Datei geholt – nach einer Wartezeit einfach noch einmal starten.
# Braucht: jq, zip, unzip, curl, Node.js ≥ 20 (web-ext kommt über npx).
set -euo pipefail
[ $# -eq 1 ] || { echo "Aufruf: $0 <ausgabeordner>" >&2; exit 2; }
: "${WEB_EXT_API_KEY:?fehlt (JWT-Aussteller von addons.mozilla.org)}"
: "${WEB_EXT_API_SECRET:?fehlt (JWT-Geheimnis von addons.mozilla.org)}"
# Beim Kopieren in ein Secret rutscht leicht ein Zeilenumbruch mit; Mozilla meldet dann „Unknown JWT iss“
WEB_EXT_API_KEY="${WEB_EXT_API_KEY//[[:space:]]/}"
WEB_EXT_API_SECRET="${WEB_EXT_API_SECRET//[[:space:]]/}"
export WEB_EXT_API_KEY WEB_EXT_API_SECRET
WEB_EXT="web-ext@${WEB_EXT_VERSION:-10.10.0}"
api="${AMO_BASE_URL:-https://addons.mozilla.org/api/v5/}"

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$(mkdir -p "$1" && cd "$1" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

"$root/packaging/extension/build.sh" "$work/zip" >/dev/null
mkdir "$work/src" "$work/signed"
unzip -q "$work"/zip/*-firefox.zip -d "$work/src"
version="$(jq -r .version "$work/src/manifest.json")"
id="$(jq -r .browser_specific_settings.gecko.id "$work/src/manifest.json")"
xpi="$out/stream-analyzer-extension-${version}-firefox.xpi"

# GET mit kurzlebigem JWT (HS256); der Kopf geht über stdin, damit er nicht in der Prozessliste steht
amo_get() { # <url> <zieldatei> → HTTP-Status
  node -e '
    const c = require("crypto"), b = o => Buffer.from(JSON.stringify(o)).toString("base64url");
    const iat = Math.floor(Date.now() / 1000);
    const p = b({ alg: "HS256", typ: "JWT" }) + "."
      + b({ iss: process.env.WEB_EXT_API_KEY, jti: c.randomUUID(), iat, exp: iat + 240 });
    const s = c.createHmac("sha256", process.env.WEB_EXT_API_SECRET).update(p).digest("base64url");
    console.log(`header = "Authorization: JWT ${p}.${s}"`);
  ' | curl -sSL -K - -o "$2" -w '%{http_code}' "$1"
}

code="$(amo_get "${api}addons/addon/$id/versions/v$version/" "$work/version.json")"
case "$code" in
  200)
    status="$(jq -r .file.status "$work/version.json")"
    echo "Version $version ist bei Mozilla schon eingereicht (Status: $status)."
    case "$status" in
      public) ;;
      unreviewed) echo "Mozilla prüft noch. Später erneut starten." >&2; exit 3 ;;
      *) echo "Abgelehnt oder deaktiviert, siehe https://addons.mozilla.org/developers/" >&2; exit 1 ;;
    esac
    code="$(amo_get "$(jq -r .file.url "$work/version.json")" "$work/signed/a.xpi")"
    [ "$code" = 200 ] || { echo "Herunterladen fehlgeschlagen (HTTP $code)" >&2; exit 1; }
    ;;
  404)
    echo "Reiche Version $version bei Mozilla ein …"
    npx --yes "$WEB_EXT" lint --source-dir "$work/src"
    npx --yes "$WEB_EXT" sign --no-input --no-config-discovery --channel unlisted \
      --amo-metadata "$root/packaging/extension/amo-metadata.json" \
      --amo-base-url "$api" --source-dir "$work/src" --artifacts-dir "$work/signed"
    ;;
  *)
    echo "Mozilla antwortet mit HTTP $code:" >&2
    head -c 500 "$work/version.json" >&2; echo >&2
    exit 1 ;;
esac

# Nur eine wirklich von Mozilla signierte Datei ausliefern
signed="$(find "$work/signed" -name '*.xpi' | head -1)"
[ -n "$signed" ] || { echo "Keine .xpi erhalten" >&2; exit 1; }
unzip -tq "$signed" META-INF/mozilla.rsa >/dev/null || { echo "Die Datei trägt keine Mozilla-Signatur" >&2; exit 1; }
[ "$(unzip -p "$signed" manifest.json | jq -r .version)" = "$version" ] || { echo "Falsche Version in der .xpi" >&2; exit 1; }
install -m 644 "$signed" "$xpi"
(cd "$out" && sha256sum "$(basename "$xpi")" > "$(basename "$xpi").sha256")
echo "$xpi"
