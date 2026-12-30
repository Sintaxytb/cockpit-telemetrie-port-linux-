// Configuration du jeu : repère le dossier d'installation de Star Citizen et édite son user.cfg
// (variables de télémétrie documentées dans le SDK, docs/telemetry-service.md).
//
// Ajout à l'app. Règles : on ne touche qu'aux clés demandées, toutes les autres lignes restent
// identiques ; l'original est copié dans user.cfg.bak à la première écriture, puis jamais écrasé ; l'écriture passe par un
// fichier temporaire puis un renommage, pour ne jamais laisser un user.cfg à moitié écrit.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lang::tr;

/// Clés que l'app sait lire et écrire. Pas la phrase de passe : le joueur la copie depuis le jeu, et sa ligne reste intacte.
pub const KEYS: &[&str] = &[
    "server.game.telemetry.enabled",
    "server.game.telemetry.debug.displayinfo",
    "server.game.telemetry.trigger.actions.enabled",
];

#[derive(Serialize)]
pub struct CfgState {
    pub dir: String,
    pub cfg_path: String,
    /// Le dossier contient Data.p4k : c'est bien un dossier de jeu (LIVE, PTU…).
    pub looks_like_game: bool,
    pub cfg_exists: bool,
    /// Valeurs actuelles des clés connues (absentes = non définies dans user.cfg).
    pub values: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub struct CfgChange {
    pub key: String,
    /// Some(valeur) = définir ; None = retirer la ligne.
    pub value: Option<String>,
}

/// Fichier `name` du dossier, quelle que soit la casse. Pour le jeu, même sous Wine, « USER.cfg » et « user.cfg » sont un
/// seul fichier ; sous Linux, l'app en créerait un second à côté.
fn entry(dir: &Path, name: &str) -> PathBuf {
    let exact = dir.join(name);
    if exact.exists() {
        return exact;
    }
    let same = |e: &fs::DirEntry| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name));
    fs::read_dir(dir).ok().and_then(|mut l| l.find_map(|e| e.ok().filter(same))).map_or(exact, |e| e.path())
}

fn cfg_path(dir: &Path) -> PathBuf {
    entry(dir, "user.cfg")
}

/// Découpe une ligne "clé = valeur" ou "clé valeur". Ignore commentaires et lignes vides.
fn parse_line(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with(';') || t.starts_with("--") || t.starts_with("//") || t.starts_with('#') {
        return None;
    }
    let (k, v) = match t.find('=') {
        Some(i) => (&t[..i], &t[i + 1..]),
        None => match t.find(char::is_whitespace) {
            Some(i) => (&t[..i], &t[i..]),
            None => (t, ""),
        },
    };
    let k = k.trim();
    if k.is_empty() || k.contains(char::is_whitespace) {
        return None;
    }
    Some((k.to_ascii_lowercase(), v.trim().to_string()))
}

/// Lit le fichier octet par octet (Latin-1) : un user.cfg qui n'est pas en UTF-8 reste intact à la réécriture.
fn read_text(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(bytes.strip_prefix(BOM).unwrap_or(&bytes).iter().map(|&b| b as char).collect())
}
const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Inverse de read_text : chaque caractère redevient son octet d'origine.
fn to_bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| c as u32 as u8).collect()
}

pub fn read_state(dir: &str) -> CfgState {
    let d = PathBuf::from(dir);
    let p = cfg_path(&d);
    let mut values = BTreeMap::new();
    let cfg_exists = p.is_file();
    if let Ok(text) = read_text(&p) {
        for line in text.lines() {
            if let Some((k, v)) = parse_line(line) {
                if KEYS.contains(&k.as_str()) {
                    values.insert(k, v); // la dernière occurrence l'emporte, comme dans le jeu
                }
            }
        }
    }
    CfgState {
        dir: dir.to_string(),
        cfg_path: p.to_string_lossy().into_owned(),
        looks_like_game: entry(&d, "Data.p4k").is_file(),
        cfg_exists,
        values,
    }
}

/// Applique les changements au texte de user.cfg et renvoie le nouveau texte.
pub fn apply_to_text(text: &str, changes: &[CfgChange]) -> String {
    let nl = if text.contains("\r\n") || text.is_empty() { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for ch in changes {
        let key = ch.key.to_ascii_lowercase();
        // On retire toutes les occurrences existantes de la clé…
        let first = lines.iter().position(|l| parse_line(l).is_some_and(|(k, _)| k == key));
        lines.retain(|l| !parse_line(l).is_some_and(|(k, _)| k == key));
        // …puis on remet la nouvelle valeur à la place de la première, ou à la fin.
        if let Some(v) = &ch.value {
            let new_line = format!("{} = {}", ch.key, v);
            match first {
                Some(i) if i <= lines.len() => lines.insert(i, new_line),
                _ => lines.push(new_line),
            }
        }
    }
    let mut out = lines.join(nl);
    out.push_str(nl);
    out
}

fn validate(changes: &[CfgChange]) -> Result<(), String> {
    for ch in changes {
        if !KEYS.contains(&ch.key.to_ascii_lowercase().as_str()) {
            return Err(tr(format!("Clé non prise en charge : {}", ch.key), format!("Unsupported key: {}", ch.key)));
        }
        if let Some(v) = &ch.value {
            let ok = !v.is_empty() && v.len() <= 128 && v.trim() == v && v.chars().all(|c| c == ' ' || c.is_ascii_graphic());
            if !ok {
                return Err(tr(
                    format!("Valeur invalide pour {} (1 à 128 caractères ASCII, sans espace au début ni à la fin).", ch.key),
                    format!("Invalid value for {} (1 to 128 ASCII characters, no space at the start or end).", ch.key),
                ));
            }
        }
    }
    Ok(())
}

pub fn write(dir: &str, changes: &[CfgChange]) -> Result<CfgState, String> {
    validate(changes)?;
    let d = PathBuf::from(dir);
    if !d.is_dir() {
        return Err(tr("Ce dossier n'existe pas.", "This folder does not exist.").into());
    }
    let p = cfg_path(&d);
    let old = if p.is_file() { read_text(&p).map_err(|e| tr(format!("Lecture de user.cfg impossible : {e}"), format!("Cannot read user.cfg: {e}")))? } else { String::new() };
    let new = apply_to_text(&old, changes);
    let denied = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::PermissionDenied if cfg!(windows) => tr(
            "Windows refuse l'écriture dans ce dossier (droits insuffisants). Ferme l'app, fais un clic droit \
             sur l'exe > « Exécuter en tant qu'administrateur », applique, puis relance-la normalement.",
            "Windows refuses to write to this folder (insufficient rights). Close the app, right-click \
             the exe > \"Run as administrator\", apply, then start it again normally.",
        )
        .to_string(),
        std::io::ErrorKind::PermissionDenied => tr(
            "Écriture refusée dans ce dossier (droits insuffisants). Vérifie que le dossier du jeu appartient à ton utilisateur ; \
             inutile de lancer l'app en root.",
            "Cannot write to this folder (insufficient rights). Check that the game folder belongs to your user; \
             there is no need to run the app as root.",
        )
        .to_string(),
        std::io::ErrorKind::ReadOnlyFilesystem => tr(
            "Ce disque est monté en lecture seule. Pour une partition Windows, désactive le démarrage rapide de Windows, \
             éteins-le complètement, puis remonte le disque.",
            "This drive is mounted read-only. For a Windows partition, turn off Windows fast startup, \
             shut Windows down completely, then mount the drive again.",
        )
        .to_string(),
        _ => tr(format!("Écriture impossible : {e}"), format!("Cannot write: {e}")),
    };
    // La première sauvegarde est l'original : on ne l'écrase jamais.
    let bak = d.join("user.cfg.bak");
    if p.is_file() && !bak.exists() {
        fs::copy(&p, &bak).map_err(denied)?;
    }
    let tmp = d.join("user.cfg.cockpit-tmp");
    fs::write(&tmp, to_bytes(&new)).map_err(denied)?;
    fs::rename(&tmp, &p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        denied(e)
    })?;
    Ok(read_state(dir))
}

/// Emplacements habituels du jeu sur un disque Windows, ou dans le disque C: de Wine.
const ROOTS: &[&[&str]] = &[
    &["Program Files", "Roberts Space Industries", "StarCitizen"],
    &["Roberts Space Industries", "StarCitizen"],
    &["Games", "Roberts Space Industries", "StarCitizen"],
    &["Games", "StarCitizen"],
    &["StarCitizen"],
];
const CHANNELS: &[&str] = &["LIVE", "PTU", "EPTU", "HOTFIX", "TECH-PREVIEW"];

/// Dossiers de jeu (contenant Data.p4k) d'un disque.
fn games_on(drive: &Path) -> Vec<PathBuf> {
    let dirs = ROOTS.iter().map(|r| drive.join(r.iter().collect::<PathBuf>()));
    dirs.flat_map(|d| CHANNELS.iter().map(move |c| d.join(c))).filter(|d| d.join("Data.p4k").is_file()).collect()
}

/// Dossiers de jeu probables (contenant Data.p4k), sur tous les lecteurs.
#[cfg(windows)]
pub fn detect() -> Vec<String> {
    let drives = (b'C'..=b'Z').map(|l| PathBuf::from(format!("{}:\\", l as char))).filter(|d| d.exists());
    drives.flat_map(|d| games_on(&d)).map(|d| d.to_string_lossy().into_owned()).collect()
}

/// Dossiers de jeu probables, dans les préfixes Wine des lanceurs courants et sur les disques montés.
#[cfg(not(windows))]
pub fn detect() -> Vec<String> {
    std::env::var_os("HOME").map(|home| linux::detect(Path::new(&home), &linux::mounts())).unwrap_or_default()
}

/// Sous Linux, le jeu tourne avec Wine ou Proton : son disque C: est le dossier drive_c d'un « préfixe ».
#[cfg(not(windows))]
mod linux {
    use super::*;

    fn subdirs(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        v.sort();
        v
    }

    /// Disques montés à la main ou par le bureau, par exemple une partition Windows.
    pub fn mounts() -> Vec<PathBuf> {
        let mut v = subdirs(Path::new("/mnt"));
        for base in ["/media", "/run/media"] {
            for d in subdirs(Path::new(base)) {
                v.extend(subdirs(&d)); // /media/<utilisateur>/<disque>
                v.push(d);
            }
        }
        v
    }

    /// Dossier noté par LUG Helper (starcitizen-lug), l'outil d'installation de la communauté.
    fn lug(home: &Path, file: &str) -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        let text = config.into_iter().chain([home.join(".config")]).find_map(|c| fs::read_to_string(c.join("starcitizen-lug").join(file)).ok())?;
        Some(PathBuf::from(text.trim())).filter(|p| p.is_absolute())
    }

    /// Préfixes notés par Lutris : ligne « prefix: /chemin » de chaque jeu.
    fn lutris(home: &Path) -> Vec<PathBuf> {
        let dirs = [
            ".local/share/lutris/games",
            ".config/lutris/games",
            ".var/app/net.lutris.Lutris/data/lutris/games",
            ".var/app/net.lutris.Lutris/config/lutris/games",
        ];
        let files = dirs.iter().flat_map(|d| fs::read_dir(home.join(d)).into_iter().flatten().flatten());
        let texts = files.filter_map(|f| fs::read_to_string(f.path()).ok());
        texts
            .flat_map(|t| t.lines().filter_map(|l| l.trim().strip_prefix("prefix:").map(|p| PathBuf::from(p.trim().trim_matches(['"', '\''])))).collect::<Vec<_>>())
            .filter(|p| p.is_absolute())
            .collect()
    }

    /// Préfixes Proton des bibliothèques Steam (le jeu y est ajouté comme « jeu non Steam »).
    fn steam(home: &Path) -> Vec<PathBuf> {
        let mut libraries = Vec::new();
        for base in [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"] {
            let base = home.join(base);
            // Lignes « "path"  "/disque/SteamLibrary" ».
            let vdf = fs::read_to_string(base.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
            libraries.extend(vdf.lines().filter_map(|l| Some(PathBuf::from(l.trim().strip_prefix("\"path\"")?.trim().trim_matches('"')))));
            libraries.push(base);
        }
        libraries.iter().flat_map(|l| subdirs(&l.join("steamapps/compatdata"))).map(|d| d.join("pfx")).collect()
    }

    fn prefixes(home: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = lug(home, "winedir.conf").into_iter().collect();
        v.extend(std::env::var_os("WINEPREFIX").map(PathBuf::from));
        v.push(home.join(".wine"));
        // Lanceurs qui rangent un préfixe par jeu dans un même dossier.
        for parent in [
            "Games",
            "Games/Heroic/Prefixes",
            "Games/Heroic/Prefixes/default",
            "Games/umu",
            "Faugus",
            ".local/share/wineprefixes",
            ".local/share/bottles/bottles",
            ".var/app/com.usebottles.bottles/data/bottles/bottles",
        ] {
            v.extend(subdirs(&home.join(parent)));
        }
        v.extend(lutris(home));
        v.extend(steam(home));
        v
    }

    pub fn detect(home: &Path, mounts: &[PathBuf]) -> Vec<String> {
        let mut games = Vec::new();
        // Selon sa version, LUG Helper note le dossier StarCitizen ou directement LIVE.
        if let Some(d) = lug(home, "gamedir.conf") {
            games.extend(CHANNELS.iter().map(|c| d.join(c)).chain([d.clone()]).filter(|d| d.join("Data.p4k").is_file()));
        }
        for p in prefixes(home) {
            games.extend(games_on(&p.join("drive_c")));
            // Autres lettres de lecteur du préfixe : des liens vers les vrais dossiers.
            for drive in subdirs(&p.join("dosdevices")) {
                games.extend(games_on(&drive));
            }
        }
        for m in mounts {
            games.extend(games_on(m));
        }
        // Un même dossier s'atteint par plusieurs liens (c:, z:, ~/.steam) : une seule ligne, au premier chemin trouvé.
        let mut seen = std::collections::HashSet::new();
        games.retain(|d| seen.insert(fs::canonicalize(d).unwrap_or_else(|_| d.clone())));
        games.into_iter().map(|d| d.to_string_lossy().into_owned()).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::fs::symlink;

        fn temp(name: &str) -> PathBuf {
            let d = std::env::temp_dir().join(format!("cockpit-detect-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            d
        }

        /// Crée un dossier de jeu et renvoie son chemin.
        fn game(dir: PathBuf) -> String {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("Data.p4k"), "").unwrap();
            dir.to_str().unwrap().into()
        }

        fn put(path: PathBuf, text: String) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        const RSI: &str = "drive_c/Program Files/Roberts Space Industries/StarCitizen";

        #[test]
        fn finds_every_launcher() {
            let (home, disk) = (temp("home"), temp("disk"));
            let mut expected = vec![
                game(home.join(".wine").join(RSI).join("LIVE")),
                game(home.join("Games/star-citizen").join(RSI).join("LIVE")),
                game(home.join("Games/star-citizen").join(RSI).join("PTU")),
                game(home.join("Games/Heroic/Prefixes/default/Star Citizen").join(RSI).join("LIVE")),
                game(home.join(".var/app/com.usebottles.bottles/data/bottles/bottles/sc").join(RSI).join("LIVE")),
                game(disk.join("lug").join(RSI).join("LIVE")),
                game(disk.join("lutris").join(RSI).join("LIVE")),
                game(disk.join("steam/steamapps/compatdata/123/pfx").join(RSI).join("LIVE")),
                game(disk.join("ailleurs/StarCitizen/LIVE")),
                game(disk.join("windows/Program Files/Roberts Space Industries/StarCitizen/LIVE")),
            ];
            put(home.join(".config/starcitizen-lug/winedir.conf"), format!("{}\n", disk.join("lug").display()));
            put(home.join(".config/starcitizen-lug/gamedir.conf"), format!("{}\n", disk.join("ailleurs/StarCitizen").display()));
            put(home.join(".local/share/lutris/games/sc.yml"), format!("game:\n  exe: x\n  prefix: {}\n", disk.join("lutris").display()));
            put(home.join(".local/share/Steam/steamapps/libraryfolders.vdf"), format!("\"0\"\n{{\n\t\"path\"\t\t\"{}\"\n}}\n", disk.join("steam").display()));
            // Installation incomplète, sans Data.p4k.
            fs::create_dir_all(home.join("Games/vide").join(RSI).join("LIVE")).unwrap();

            let mut found = detect(&home, &[disk.join("windows")]);
            found.sort();
            expected.sort();
            assert_eq!(found, expected);
            fs::remove_dir_all(home).unwrap();
            fs::remove_dir_all(disk).unwrap();
        }

        #[test]
        fn follows_drive_letters_and_lists_a_folder_once() {
            let (home, disk) = (temp("home2"), temp("disk2"));
            let c = game(home.join(".wine").join(RSI).join("LIVE"));
            game(disk.join("StarCitizen/LIVE"));
            let dos = home.join(".wine/dosdevices");
            fs::create_dir_all(&dos).unwrap();
            symlink("../drive_c", dos.join("c:")).unwrap();
            symlink(&disk, dos.join("d:")).unwrap();
            let d = dos.join("d:/StarCitizen/LIVE").to_str().unwrap().to_owned();
            assert_eq!(detect(&home, std::slice::from_ref(&disk)), [c, d]);
            fs::remove_dir_all(home).unwrap();
            fs::remove_dir_all(disk).unwrap();
        }

        #[test]
        fn existing_cfg_is_found_whatever_its_case() {
            let dir = temp("casse");
            fs::write(dir.join("USER.cfg"), "a = 1\n").unwrap();
            fs::write(dir.join("data.p4k"), "").unwrap();
            let st = write(dir.to_str().unwrap(), &[CfgChange { key: KEYS[0].into(), value: Some("1".into()) }]).unwrap();
            assert!(st.looks_like_game && st.cfg_exists);
            assert_eq!(fs::read_to_string(dir.join("USER.cfg")).unwrap(), format!("a = 1\n{} = 1\n", KEYS[0]));
            assert!(!dir.join("user.cfg").exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(k: &str, v: Option<&str>) -> CfgChange {
        CfgChange { key: k.into(), value: v.map(str::to_owned) }
    }

    #[test]
    fn keeps_other_lines_and_updates_in_place() {
        let src = "r_displayinfo = 0\r\n; commentaire\r\nserver.game.telemetry.enabled = 0\r\ng_language = french_(france)\r\n";
        let out = apply_to_text(src, &[ch("server.game.telemetry.enabled", Some("1"))]);
        assert_eq!(out, "r_displayinfo = 0\r\n; commentaire\r\nserver.game.telemetry.enabled = 1\r\ng_language = french_(france)\r\n");
    }

    #[test]
    fn appends_missing_and_removes_duplicates() {
        let src = "Server.Game.Telemetry.Enabled 0\nfoo = 1\nserver.game.telemetry.enabled=0\n";
        let out = apply_to_text(src, &[
            ch("server.game.telemetry.enabled", Some("1")),
            ch("server.game.telemetry.debug.displayinfo", Some("1")),
        ]);
        assert_eq!(out, "server.game.telemetry.enabled = 1\nfoo = 1\nserver.game.telemetry.debug.displayinfo = 1\n");
    }

    #[test]
    fn removes_key() {
        let out = apply_to_text("a = 1\r\nserver.game.telemetry.debug.displayinfo = 1\r\n", &[ch("server.game.telemetry.debug.displayinfo", None)]);
        assert_eq!(out, "a = 1\r\n");
    }

    #[test]
    fn existing_passphrase_is_kept_and_never_reported() {
        let dir = std::env::temp_dir().join(format!("cockpit-cfg-test3-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("user.cfg"), "server.game.telemetry.passphrase = secret\r\n").unwrap();
        let st = write(dir.to_str().unwrap(), &[ch("server.game.telemetry.enabled", Some("1"))]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("user.cfg")).unwrap(), "server.game.telemetry.passphrase = secret\r\nserver.game.telemetry.enabled = 1\r\n");
        assert!(!st.values.values().any(|v| v == "secret"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn empty_file_gets_crlf() {
        assert_eq!(apply_to_text("", &[ch("server.game.telemetry.enabled", Some("1"))]), "server.game.telemetry.enabled = 1\r\n");
    }

    #[test]
    fn rejects_unknown_key_and_bad_values() {
        assert!(validate(&[ch("r_displayinfo", Some("1"))]).is_err());
        assert!(validate(&[ch("server.game.telemetry.enabled", Some(" 1"))]).is_err());
        assert!(validate(&[ch("server.game.telemetry.enabled", Some("1"))]).is_ok());
        assert!(validate(&[ch("server.game.telemetry.passphrase", Some("abc"))]).is_err());
    }

    #[test]
    fn write_roundtrip_with_backup() {
        let dir = std::env::temp_dir().join(format!("cockpit-cfg-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("user.cfg"), "\u{feff}g_language = english\r\n").unwrap();
        let st = write(dir.to_str().unwrap(), &[ch("server.game.telemetry.enabled", Some("1"))]).unwrap();
        assert_eq!(st.values.get("server.game.telemetry.enabled").map(String::as_str), Some("1"));
        assert_eq!(fs::read_to_string(dir.join("user.cfg")).unwrap(), "g_language = english\r\nserver.game.telemetry.enabled = 1\r\n");
        assert!(dir.join("user.cfg.bak").is_file());
        assert!(!dir.join("user.cfg.cockpit-tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keeps_non_utf8_bytes_and_first_backup() {
        let dir = std::env::temp_dir().join(format!("cockpit-cfg-test2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let original = b"; r\xe9glages\r\nfoo = 1\r\n";
        fs::write(dir.join("user.cfg"), original).unwrap();
        let d = dir.to_str().unwrap();
        write(d, &[ch("server.game.telemetry.enabled", Some("1"))]).unwrap();
        write(d, &[ch("server.game.telemetry.enabled", Some("0"))]).unwrap();
        assert!(fs::read(dir.join("user.cfg")).unwrap().starts_with(original));
        assert_eq!(fs::read(dir.join("user.cfg.bak")).unwrap(), original);
        fs::remove_dir_all(&dir).unwrap();
    }
}
