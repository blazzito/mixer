//! Qué tipo de app es cada ejecutable, para mandar las apps nuevas al canal
//! que las recibe ("Apps automáticas" del editor de canal).
//!
//! Reglas propias y locales, sin red: el nombre del exe para chat,
//! navegadores y música/video, y la carpeta de instalación para los juegos
//! (Steam, Epic, Riot, Xbox, GOG, EA, Ubisoft, Rockstar, Amazon). Los
//! lanzadores de esas tiendas no son juegos. Lo que no se reconoce queda
//! en "Sin asignar", como siempre.

use serde::{Deserialize, Serialize};

/// Tipo de app que un canal puede recibir solo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppKind {
    Game,
    Chat,
    Browser,
    Media,
}

const CHAT: &[&str] = &[
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "slack.exe",
    "ms-teams.exe",
    "teams.exe",
    "zoom.exe",
    "telegram.exe",
    "whatsapp.exe",
    "whatsapp.root.exe",
    "skype.exe",
    "signal.exe",
    "element.exe",
    "mumble.exe",
    "ts3client_win64.exe",
    "teamspeak.exe",
    "guilded.exe",
    "viber.exe",
    "webex.exe",
    "ciscocollabhost.exe",
];

const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
    "zen.exe",
    "librewolf.exe",
    "waterfox.exe",
    "floorp.exe",
    "chromium.exe",
    "thorium.exe",
    "yandex.exe",
];

const MEDIA: &[&str] = &[
    "spotify.exe",
    "vlc.exe",
    "foobar2000.exe",
    "itunes.exe",
    "applemusic.exe",
    "wmplayer.exe",
    "microsoft.media.player.exe",
    "mpc-hc.exe",
    "mpc-hc64.exe",
    "mpc-be.exe",
    "mpc-be64.exe",
    "potplayer.exe",
    "potplayermini.exe",
    "potplayermini64.exe",
    "mpv.exe",
    "aimp.exe",
    "musicbee.exe",
    "tidal.exe",
    "deezer.exe",
    "amazon music.exe",
    "plex.exe",
    "plexamp.exe",
    "kodi.exe",
    "audacious.exe",
];

/// Carpetas donde las tiendas instalan los juegos (en minúsculas, con `\`).
const GAME_FOLDERS: &[&str] = &[
    r"\steamapps\common\",
    r"\epic games\",
    r"\riot games\",
    r"\xboxgames\",
    r"\gog galaxy\games\",
    r"\gog games\",
    r"\ea games\",
    r"\electronic arts\",
    r"\ubisoft game launcher\games\",
    r"\rockstar games\",
    r"\amazon games\library\",
    r"\battlestate games\",
];

/// Lanzadores y ayudantes de las tiendas: viven en esas carpetas pero no
/// son juegos.
const LAUNCHERS: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "epiconlineservices.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
    "battle.net.exe",
    "eadesktop.exe",
    "eabackgroundservice.exe",
    "upc.exe",
    "ubisoftconnect.exe",
    "galaxyclient.exe",
    "launcher.exe",
    "rockstarservice.exe",
    "socialclubhelper.exe",
    "amazon games ui.exe",
];

/// Tipo de una app por su exe (en minúsculas) y, si se conoce, su ruta.
pub fn classify(exe: &str, path: Option<&str>) -> Option<AppKind> {
    let exe = exe.to_lowercase();
    if CHAT.contains(&exe.as_str()) {
        return Some(AppKind::Chat);
    }
    if BROWSERS.contains(&exe.as_str()) {
        return Some(AppKind::Browser);
    }
    if MEDIA.contains(&exe.as_str()) {
        return Some(AppKind::Media);
    }
    if LAUNCHERS.contains(&exe.as_str()) {
        return None;
    }
    let path = path?.to_lowercase().replace('/', r"\");
    GAME_FOLDERS
        .iter()
        .any(|folder| path.contains(folder))
        .then_some(AppKind::Game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_apps_por_nombre() {
        assert_eq!(classify("Discord.exe", None), Some(AppKind::Chat));
        assert_eq!(classify("ms-teams.exe", None), Some(AppKind::Chat));
        assert_eq!(classify("chrome.exe", None), Some(AppKind::Browser));
        assert_eq!(classify("spotify.exe", None), Some(AppKind::Media));
        assert_eq!(classify("notepad.exe", None), None);
    }

    #[test]
    fn reconoce_juegos_por_carpeta() {
        let fortnite = r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe";
        assert_eq!(
            classify("fortniteclient-win64-shipping.exe", Some(fortnite)),
            Some(AppKind::Game)
        );
        let steam = r"D:\SteamLibrary\steamapps\common\Hades\x64\Hades.exe";
        assert_eq!(classify("hades.exe", Some(steam)), Some(AppKind::Game));
        let xbox = "C:/XboxGames/Halo/Content/halo.exe";
        assert_eq!(classify("halo.exe", Some(xbox)), Some(AppKind::Game));
        // Sin ruta no se puede saber.
        assert_eq!(classify("hades.exe", None), None);
    }

    #[test]
    fn los_lanzadores_no_son_juegos() {
        let epic = r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe";
        assert_eq!(classify("epicgameslauncher.exe", Some(epic)), None);
        let steam = r"C:\Program Files (x86)\Steam\steamapps\common\Steamworks Shared\steam.exe";
        assert_eq!(classify("steam.exe", Some(steam)), None);
    }
}
