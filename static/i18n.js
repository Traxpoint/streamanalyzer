// Übersetzungen (Deutsch/Englisch). Neue Texte immer in beiden Sprachen pflegen.
"use strict";
const I18N = {
  de: {
    "layout": "Anzahl Fenster", "helper.state": "Verbindung zum Helfer auf diesem PC",
    "sources": "Quellen", "log": "Protokoll", "language": "Sprache", "help": "Hilfe (F1)", "logout": "Abmelden",
    "log.title": "Analyse-Protokoll", "log.load": "Gespeichertes laden", "log.clear": "Leeren",
    "level.all": "Alle", "level.warn": "Warnungen + Fehler", "level.error": "Nur Fehler",
    "username": "Benutzer", "password": "Passwort", "login": "Anmelden",
    "pw.title": "Passwort ändern", "pw.hint": "Bitte ein eigenes Passwort mit mindestens 8 Zeichen festlegen.",
    "pw.old": "Bisheriges Passwort", "pw.new": "Neues Passwort", "pw.repeat": "Neues Passwort wiederholen",
    "pw.show": "Passwort anzeigen", "pw.hide": "Passwort verbergen", "save": "Speichern", "cancel": "Abbrechen",
    "sources.hint": "Adressen werden nur auf dem PC des Nutzers geöffnet (Helfer oder VLC), nie vom Controller. Beispiele: udp://@239.1.1.1:5000, srt://10.0.0.5:9000, rtsp://kamera/stream, https://server/live.m3u8",
    "name": "Name", "group": "Gruppe", "address": "Adresse", "add": "Hinzufügen", "remove": "Entfernen",
    "play": "Abspielen", "stop": "Stoppen", "mute": "Ton an/aus", "volume": "Lautstärke",
    "details": "Details und Messwerte", "fullscreen": "Vollbild",
    "src.placeholder": "Quelle wählen oder Adresse eingeben",
    "tile.empty": "Keine Quelle", "tile.connecting": "Verbinde …", "tile.playing": "Läuft",
    "tile.error": "Fehler", "tile.ended": "Ende", "tile.stopped": "Gestoppt", "tile.reconnect": "Neuer Versuch …",
    "helper.ok": "Helfer verbunden", "helper.missing": "Helfer nicht erreichbar",
    "helper.notallowed": "Helfer erreichbar, dieser Controller ist dort aber noch nicht zugelassen.",
    "helper.allow": "Controller im Helfer zulassen",
    "helper.install": "Für die Wiedergabe wird der StreamAnalyzer-Helfer auf diesem PC benötigt. Er empfängt die Ströme direkt von der Quelle; der Controller ist nicht im Datenweg.",
    "helper.stopped": "Der Helfer läuft nicht.",
    "helper.startbtn": "Helfer starten",
    "helper.installbtn": "Helfer installieren",
    "helper.starting": "Wird gestartet … Fragt der Browser nach, das Öffnen von StreamAnalyzer erlauben (am besten immer).",
    "helper.startfailed": "Der Helfer ist nicht gestartet. Ist er auf diesem PC installiert?",
    "helper.step1": "1. Paket für dieses System laden:",
    "helper.step2": "2. Im Terminal installieren (oder die geladene Datei öffnen):",
    "helper.step3": "Danach auf „Helfer starten“ klicken.",
    "helper.waiting": "Nach der Installation startet der Helfer hier von selbst.",
    "helper.copy": "Kopieren",
    "helper.copied": "Kopiert",
    "helper.morefiles": "Weitere Dateien:",
    "helper.ext": "Der Helfer läuft nicht. Die StreamAnalyzer-Erweiterung kann ihn starten.",
    "helper.exthint": "Bequemer: Firefox mit der StreamAnalyzer-Erweiterung, dann startet der Helfer von selbst.",
    "vlc.open": "In VLC öffnen", "vlc.mode": "Wiedergabe mit VLC", "vlc.download": "VLC herunterladen", "vlc.installed": "VLC ist installiert",
    "vlc.install": "Auf diesem System läuft die Wiedergabe mit VLC. VLC einmal installieren, dann öffnet ▶ die Quelle direkt in VLC. Der Browser lädt dafür eine kleine .xspf-Datei; diese öffnen.",
    "vlc.ready": "Mit ▶ in VLC öffnen", "vlc.unsupported": "Dieses Protokoll kann VLC nicht öffnen.",
    "vlc.opened": "An VLC übergeben: die heruntergeladene .xspf-Datei öffnen. Oder diese Adresse in VLC unter Medien, Netzwerkstream öffnen eintragen:",
    "vlc.rtsp": "Das VLC aus den Paketquellen von Debian und Ubuntu kann kein RTSP. Dafür den Helfer oder VLC als Snap verwenden.",
    "vlc.srtlistener": "SRT-Empfang mit mode=listener kann VLC erst ab Version 3.0.24.",
    "helper.vlchint": "Kein Debian oder Ubuntu, oder ohne Helfer: Quelle wählen und im Fenster auf VLC klicken.",
    "mode.webcodecs": "Browser (GPU)", "mode.ffmpeg": "Helfer (FFmpeg)",
    "no.webcodecs": "Dieser Browser kann kein WebCodecs. Bitte einen aktuellen Firefox verwenden – bis dahin dekodiert der Helfer.",
    "err.invalid_credentials": "Benutzer oder Passwort falsch.", "err.too_many_attempts": "Zu viele Versuche, bitte eine Minute warten.",
    "err.password_too_weak": "Passwort zu kurz (mindestens 8 Zeichen) oder unzulässig.",
    "err.password_mismatch": "Die beiden neuen Passwörter stimmen nicht überein.",
    "info.unplayable": "Nicht abspielbar", "info.format": "Format", "info.video": "Video", "info.audio": "Audio", "info.bitrate": "Bitrate",
    "info.decode": "Dekodierung", "info.gop": "GOP", "info.corrupt": "Beschädigte Pakete", "info.dropped": "Verworfen",
    "info.decerr": "Dekodierfehler", "info.tools": "Prüfung", "info.disc": "Zeitsprünge",
    "tools.tsduck.missing": "TSDuck nicht installiert",
  },
  en: {
    "layout": "Number of windows", "helper.state": "Connection to the helper on this PC",
    "sources": "Sources", "log": "Log", "language": "Language", "help": "Help (F1)", "logout": "Sign out",
    "log.title": "Analysis log", "log.load": "Load saved", "log.clear": "Clear",
    "level.all": "All", "level.warn": "Warnings + errors", "level.error": "Errors only",
    "username": "User", "password": "Password", "login": "Sign in",
    "pw.title": "Change password", "pw.hint": "Please set your own password with at least 8 characters.",
    "pw.old": "Current password", "pw.new": "New password", "pw.repeat": "Repeat new password",
    "pw.show": "Show password", "pw.hide": "Hide password", "save": "Save", "cancel": "Cancel",
    "sources.hint": "Addresses are only opened on the user's PC (helper or VLC), never by the controller. Examples: udp://@239.1.1.1:5000, srt://10.0.0.5:9000, rtsp://camera/stream, https://server/live.m3u8",
    "name": "Name", "group": "Group", "address": "Address", "add": "Add", "remove": "Remove",
    "play": "Play", "stop": "Stop", "mute": "Sound on/off", "volume": "Volume",
    "details": "Details and measurements", "fullscreen": "Full screen",
    "src.placeholder": "Choose a source or enter an address",
    "tile.empty": "No source", "tile.connecting": "Connecting …", "tile.playing": "Playing",
    "tile.error": "Error", "tile.ended": "Ended", "tile.stopped": "Stopped", "tile.reconnect": "Retrying …",
    "helper.ok": "Helper connected", "helper.missing": "Helper not reachable",
    "helper.notallowed": "Helper reachable, but this controller is not allowed there yet.",
    "helper.allow": "Allow this controller in the helper",
    "helper.install": "Playback needs the StreamAnalyzer helper on this PC. It receives the streams directly from the source; the controller is not in the data path.",
    "helper.stopped": "The helper is not running.",
    "helper.startbtn": "Start helper",
    "helper.installbtn": "Install helper",
    "helper.starting": "Starting … If the browser asks, allow it to open StreamAnalyzer (preferably always).",
    "helper.startfailed": "The helper did not start. Is it installed on this PC?",
    "helper.step1": "1. Download the package for this system:",
    "helper.step2": "2. Install it in a terminal (or open the downloaded file):",
    "helper.step3": "Then click “Start helper”.",
    "helper.waiting": "After installation the helper starts here by itself.",
    "helper.copy": "Copy",
    "helper.copied": "Copied",
    "helper.morefiles": "Other files:",
    "helper.ext": "The helper is not running. The StreamAnalyzer extension can start it.",
    "helper.exthint": "Easier: Firefox with the StreamAnalyzer extension; it then starts the helper by itself.",
    "vlc.open": "Open in VLC", "vlc.mode": "Playback with VLC", "vlc.download": "Download VLC", "vlc.installed": "VLC is installed",
    "vlc.install": "On this system playback uses VLC. Install VLC once, then ▶ opens the source directly in VLC. The browser downloads a small .xspf file for this; open it.",
    "vlc.ready": "Open in VLC with ▶", "vlc.unsupported": "VLC cannot open this protocol.",
    "vlc.opened": "Handed over to VLC: open the downloaded .xspf file. Or enter this address in VLC under Media, Open Network Stream:",
    "vlc.rtsp": "The VLC from the Debian and Ubuntu repositories has no RTSP support. Use the helper or the VLC snap instead.",
    "vlc.srtlistener": "SRT reception with mode=listener needs VLC 3.0.24 or newer.",
    "helper.vlchint": "Not Debian or Ubuntu, or without the helper: choose a source and click VLC in the window.",
    "mode.webcodecs": "Browser (GPU)", "mode.ffmpeg": "Helper (FFmpeg)",
    "no.webcodecs": "This browser has no WebCodecs. Please use a current Firefox – until then the helper decodes.",
    "err.invalid_credentials": "Wrong user or password.", "err.too_many_attempts": "Too many attempts, please wait a minute.",
    "err.password_too_weak": "Password too short (at least 8 characters) or not allowed.",
    "err.password_mismatch": "The two new passwords do not match.",
    "info.unplayable": "Not playable", "info.format": "Format", "info.video": "Video", "info.audio": "Audio", "info.bitrate": "Bitrate",
    "info.decode": "Decoding", "info.gop": "GOP", "info.corrupt": "Corrupt packets", "info.dropped": "Dropped",
    "info.decerr": "Decode errors", "info.tools": "Checks", "info.disc": "Timestamp jumps",
    "tools.tsduck.missing": "TSDuck not installed",
  },
};

function currentLang() {
  const saved = localStorage.getItem("sa_lang");
  if (saved && I18N[saved]) return saved;
  return (navigator.language || "en").toLowerCase().startsWith("de") ? "de" : "en";
}

function t(key) {
  const l = currentLang();
  return (I18N[l] && I18N[l][key]) || I18N.en[key] || key;
}

function applyI18n(root) {
  root = root || document;
  root.querySelectorAll("[data-i18n]").forEach(el => { el.textContent = t(el.dataset.i18n); });
  root.querySelectorAll("[data-i18n-title]").forEach(el => { el.title = t(el.dataset.i18nTitle); el.setAttribute("aria-label", el.title); });
  root.querySelectorAll("[data-i18n-ph]").forEach(el => { el.placeholder = t(el.dataset.i18nPh); });
  document.documentElement.lang = currentLang();
}
