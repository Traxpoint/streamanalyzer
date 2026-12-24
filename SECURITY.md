# Sicherheit

Sicherheitslücken bitte nicht öffentlich als Issue melden, sondern über
„Security → Report a vulnerability“ im GitHub-Repository.

## Schutzmaßnahmen

**Controller:** Login-Pflicht, Standardpasswort muss bei der ersten Anmeldung geändert werden, PBKDF2-HMAC-SHA256
mit 600 000 Runden, Login-Bremse (10 Fehlversuche → 60 s, auch bei gleichzeitigen Versuchen), Sitzungstoken nur gehasht im Speicher, Cookies
`HttpOnly`, `SameSite=Strict`, `Secure` (HTTPS), Origin-Prüfung bei schreibenden Anfragen, Body-Limit 1 MB,
Content-Security-Policy ohne Inline-Skripte; `connect-src` erlaubt nur den Helfer auf dem eigenen PC.
Der Controller öffnet keine Quellen und leitet keine Mediendaten weiter.

**Helfer:** lauscht nur auf 127.0.0.1, prüft den Host-Header (gegen DNS-Rebinding) und den Origin (nur eigene
Seite und ausdrücklich zugelassene Controller), lokale Dateien nur über die eigene Seite, Zulassen nur über eine eigene, nicht einbettbare
Bestätigungsseite, höchstens 6 gleichzeitige Wiedergaben, FFmpeg nur mit erlaubten Protokollen
(`udp, rtp, srt, rist, rtsp(s), tcp, tls, http(s), crypto`, Dateien nur bei Dateipfaden), Steuer-Nachrichten
max. 64 KiB. TSDuck wird ohne Shell mit geprüften Argumenten gestartet.

Hinweis: Andere Programme auf demselben PC können den Helfer über 127.0.0.1 erreichen (wie bei jedem lokalen Dienst).
