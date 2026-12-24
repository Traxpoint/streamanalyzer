//! Anmeldung für den Controller-Modus (übernommen und verschlankt aus AV Pilot).
//!
//! * Login ist Pflicht; ohne Benutzer wird `admin`/`password` angelegt und der Wechsel erzwungen.
//! * Passwörter: PBKDF2-HMAC-SHA256 mit 600 000 Runden.
//! * Sitzungen: im Speicher nur als SHA-256 des Tokens; Leerlauf 8 h, Höchstdauer 7 Tage.
//! * Login-Bremse: 10 Fehlversuche → 60 s Sperre je Benutzername.

use crate::fsutil;
use crate::sync::lk;
use anyhow::{bail, Result};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const KDF_ITER: u32 = 600_000;
const IDLE: Duration = Duration::from_secs(8 * 3600);
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_FAILS: u32 = 10;
/// Höchstlänge von Name und Passwort bei der Anmeldung (Bytes)
const MAX_INPUT: usize = 1024;
const LOCKOUT: Duration = Duration::from_secs(60);
pub const DEFAULT_PASSWORD: &str = "password";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub name: String,
    pub admin: bool,
    /// "pbkdf2-sha256$<iter>$<salt hex>$<hash hex>"
    pub password: String,
    #[serde(default)]
    pub must_change_password: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AuthFile {
    users: Vec<User>,
}

struct Session {
    user: String,
    created: Instant,
    last: Instant,
}

pub struct Auth {
    path: PathBuf,
    users: Mutex<Vec<User>>,
    sessions: Mutex<HashMap<String, Session>>,
    fails: Mutex<HashMap<String, (u32, Instant)>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Who {
    pub name: String,
    pub admin: bool,
    pub must_change_password: bool,
}

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("Systemzufall nicht verfügbar");
    hex(&b)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], iter: u32) -> [u8; 32] {
    let mac = Hmac::<Sha256>::new_from_slice(password).expect("HMAC nimmt jede Schlüssellänge");
    let mut m = mac.clone();
    m.update(salt);
    m.update(&1u32.to_be_bytes());
    let mut u: [u8; 32] = m.finalize().into_bytes().into();
    let mut out = u;
    for _ in 1..iter {
        let mut m = mac.clone();
        m.update(&u);
        u = m.finalize().into_bytes().into();
        for (o, x) in out.iter_mut().zip(u.iter()) {
            *o ^= x;
        }
    }
    out
}

pub fn hash_password(pw: &str) -> String {
    let salt = random_hex(16);
    let h = pbkdf2_sha256(pw.as_bytes(), salt.as_bytes(), KDF_ITER);
    format!("pbkdf2-sha256${KDF_ITER}${salt}${}", hex(&h))
}

fn verify_password(stored: &str, pw: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    let [kind, iter, salt, hash] = parts.as_slice() else {
        return false;
    };
    let (Ok(iter), Some(want)) = (iter.parse::<u32>(), unhex(hash)) else {
        return false;
    };
    if *kind != "pbkdf2-sha256" || !(1000..=10_000_000).contains(&iter) {
        return false;
    }
    let got = pbkdf2_sha256(pw.as_bytes(), salt.as_bytes(), iter);
    // Vergleich in konstanter Zeit
    want.len() == 32
        && got
            .iter()
            .zip(want.iter())
            .fold(0u8, |a, (x, y)| a | (x ^ y))
            == 0
}

fn session_key(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

impl Auth {
    pub fn load(data_dir: &std::path::Path) -> Result<Auth> {
        let path = data_dir.join("auth.json");
        let mut file: AuthFile = fsutil::load_json(&path);
        if file.users.is_empty() {
            file.users.push(User {
                name: "admin".into(),
                admin: true,
                password: hash_password(DEFAULT_PASSWORD),
                must_change_password: true,
            });
            fsutil::save_json(&path, &file)?;
            tracing::warn!("Benutzer „admin“ mit Standardpasswort angelegt – bitte bei der ersten Anmeldung ändern");
        }
        Ok(Auth {
            path,
            users: Mutex::new(file.users),
            sessions: Mutex::new(HashMap::new()),
            fails: Mutex::new(HashMap::new()),
        })
    }

    fn save(&self, users: &[User]) -> Result<()> {
        fsutil::save_json(
            &self.path,
            &AuthFile {
                users: users.to_vec(),
            },
        )
    }

    /// Prüft Name/Passwort (blockierend wegen PBKDF2: aus async-Code per spawn_blocking).
    pub fn login(&self, name: &str, pw: &str) -> Result<String> {
        if name.len() > MAX_INPUT || pw.len() > MAX_INPUT {
            bail!("invalid_credentials");
        }
        // Versuch vor der langen Berechnung zählen: sonst laufen gleichzeitige Versuche
        // an der Sperre vorbei. Eine erfolgreiche Anmeldung löscht den Zähler.
        {
            let mut fails = lk(&self.fails);
            fails.retain(|_, (_, at)| at.elapsed() < LOCKOUT);
            let e = fails.entry(name.to_string()).or_insert((0, Instant::now()));
            if e.0 >= MAX_FAILS {
                bail!("too_many_attempts");
            }
            *e = (e.0 + 1, Instant::now());
        }
        let user = lk(&self.users).iter().find(|u| u.name == name).cloned();
        let ok = match &user {
            Some(u) => verify_password(&u.password, pw),
            None => {
                // gleiche Rechenzeit wie bei vorhandenem Benutzer
                let _ = pbkdf2_sha256(pw.as_bytes(), b"dummy", KDF_ITER);
                false
            }
        };
        if !ok {
            bail!("invalid_credentials");
        }
        lk(&self.fails).remove(name);
        let token = random_hex(32);
        let now = Instant::now();
        lk(&self.sessions).insert(
            session_key(&token),
            Session {
                user: name.to_string(),
                created: now,
                last: now,
            },
        );
        Ok(token)
    }

    pub fn logout(&self, token: &str) {
        lk(&self.sessions).remove(&session_key(token));
    }

    pub fn who(&self, token: &str) -> Option<Who> {
        let user = {
            let mut sessions = lk(&self.sessions);
            sessions.retain(|_, s| s.last.elapsed() < IDLE && s.created.elapsed() < MAX_AGE);
            let s = sessions.get_mut(&session_key(token))?;
            s.last = Instant::now();
            s.user.clone()
        };
        lk(&self.users)
            .iter()
            .find(|u| u.name == user)
            .map(|u| Who {
                name: u.name.clone(),
                admin: u.admin,
                must_change_password: u.must_change_password,
            })
    }

    /// Eigenes Passwort ändern; beendet alle anderen Sitzungen des Benutzers.
    pub fn change_password(&self, token: &str, old: &str, new: &str) -> Result<()> {
        let who = self
            .who(token)
            .ok_or_else(|| anyhow::anyhow!("not_logged_in"))?;
        if new.chars().count() < 8 || new.len() > MAX_INPUT || new == DEFAULT_PASSWORD {
            bail!("password_too_weak");
        }
        let stored = lk(&self.users)
            .iter()
            .find(|u| u.name == who.name)
            .map(|u| u.password.clone())
            .unwrap_or_default();
        if !verify_password(&stored, old) {
            bail!("invalid_credentials");
        }
        let hashed = hash_password(new);
        {
            let mut users = lk(&self.users);
            let mut copy = users.clone();
            if let Some(u) = copy.iter_mut().find(|u| u.name == who.name) {
                u.password = hashed;
                u.must_change_password = false;
            }
            self.save(&copy)?;
            *users = copy;
        }
        let keep = session_key(token);
        lk(&self.sessions).retain(|k, s| s.user != who.name || *k == keep);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbkdf2_rfc7914_vector() {
        // RFC 7914, Abschnitt 11: PBKDF2-HMAC-SHA256("passwd", "salt", 1)
        let h = pbkdf2_sha256(b"passwd", b"salt", 1);
        assert_eq!(hex(&h[..16]), "55ac046e56e3089fec1691c22544b605");
    }

    #[test]
    fn parallel_guesses_are_limited() {
        let dir = std::env::temp_dir().join(format!("sa-auth-par-{}", std::process::id()));
        let a = Auth::load(&dir).unwrap();
        // billiger Hash, damit der Test schnell bleibt
        let h = pbkdf2_sha256(b"richtig", b"salz", 1000);
        lk(&a.users)[0].password = format!("pbkdf2-sha256$1000$salz${}", hex(&h));
        let checked = std::sync::atomic::AtomicU32::new(0);
        std::thread::scope(|s| {
            for _ in 0..40 {
                s.spawn(|| {
                    let e = a.login("admin", "falsch").unwrap_err().to_string();
                    if e == "invalid_credentials" {
                        checked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
        });
        assert_eq!(checked.into_inner(), MAX_FAILS);
        assert_eq!(
            a.login("admin", "richtig").unwrap_err().to_string(),
            "too_many_attempts"
        );
        // Überlange Namen landen nicht in der Tabelle, abgelaufene Einträge verschwinden
        assert!(a.login(&"x".repeat(MAX_INPUT + 1), "x").is_err());
        assert_eq!(lk(&a.fails).len(), 1);
        if let Some(old) = Instant::now().checked_sub(LOCKOUT) {
            lk(&a.fails).insert("alt".into(), (MAX_FAILS, old));
            lk(&a.fails).insert("admin".into(), (MAX_FAILS, old));
            assert!(a.login("admin", "richtig").is_ok());
            assert!(lk(&a.fails).is_empty());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn login_flow() {
        let dir = std::env::temp_dir().join(format!("sa-auth-{}", std::process::id()));
        let a = Auth::load(&dir).unwrap();
        assert!(a.login("admin", "falsch").is_err());
        let t = a.login("admin", DEFAULT_PASSWORD).unwrap();
        let w = a.who(&t).unwrap();
        assert!(w.admin && w.must_change_password);
        assert!(a.change_password(&t, DEFAULT_PASSWORD, "kurz").is_err());
        a.change_password(&t, DEFAULT_PASSWORD, "ein-langes-passwort")
            .unwrap();
        assert!(!a.who(&t).unwrap().must_change_password);
        a.logout(&t);
        assert!(a.who(&t).is_none());
        // Neu laden: Passwort bleibt gespeichert
        let b = Auth::load(&dir).unwrap();
        assert!(b.login("admin", "ein-langes-passwort").is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}
