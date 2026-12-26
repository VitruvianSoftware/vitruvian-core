// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! System session and power items: lock, sleep, log out, restart, shut down
//! and force quit (port of Freefall's `safety/system_items.py`).
//!
//! A line that triggers one runs only when the user's own request names that
//! action, and then only after the user says yes (`safety::system_check`).

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex;
use freefall_gate::Platform;
use icu_casemap::CaseMapper;
use serde_json::Value;

use crate::decide::local::readings;
use crate::element_gate::Element;

/// All six system actions, in upstream order.
pub const SYSTEM_ACTIONS: [&str; 6] = [
    "log out",
    "lock",
    "sleep",
    "restart",
    "shut down",
    "force quit",
];

/// Element kinds whose title never names a system item (`gate._kind`).
pub const NOT_PRESSED: [&str; 3] = ["cell", "text", "field"];

/// What each action does, as the planner and confirmation read it (`EFFECTS`).
pub fn effect(action: &str) -> Option<&'static str> {
    match action {
        "log out" => Some("logs the user out"),
        "lock" => Some("locks the screen"),
        "sleep" => Some("puts the computer to sleep"),
        "restart" => Some("restarts the computer"),
        "shut down" => Some("shuts the computer down"),
        "force quit" => Some("force quits an app"),
        _ => None,
    }
}

/// Bundle ids (macOS) and process names (Windows, Linux) of the system's own UI.
pub const SYSTEM_UI: &[&str] = &[
    "budgie-panel",
    "cinnamon",
    "cinnamon-session-quit",
    "com.apple.controlcenter",
    "com.apple.coreservices.uiagent",
    "com.apple.coreservicesuiagent",
    "com.apple.dock",
    "com.apple.loginwindow",
    "com.apple.systemuiserver",
    "com.apple.usernotificationcenter",
    "control center",
    "controlcenter",
    "coreservicesuiagent",
    "dock",
    "explorer",
    "gnome-session-quit",
    "gnome-shell",
    "ksmserver",
    "ksmserver-logout-greeter",
    "lockapp",
    "loginwindow",
    "logonui",
    "lxpanel",
    "lxqt-leave",
    "lxqt-panel",
    "mate-panel",
    "mate-session",
    "plasmashell",
    "searchapp",
    "searchhost",
    "shellexperiencehost",
    "startmenuexperiencehost",
    "systemuiserver",
    "usernotificationcenter",
    "wlogout",
    "xfce4-panel",
    "xfce4-session",
    "xfce4-session-logout",
];

const TRIM_CHARS: &[char] = &[
    ' ', '.', '…', '!', '?', ':', '"', '\'', '“', '”', '„', '«', '»', '「', '」', '『', '』', '‘',
    '’',
];

const TITLES_SRC: &[(&str, &str)] = &[
    (
        "log out",
        r#"\A(?:(?:log ?out(?: .+)?|log ?off|(?:.+ )?abmelden|fermer la session(?: de .+)?|se deconnecter|deconnexion|cerrar (?:la )?sesion(?: de .+)?|(?:encerrar|terminar) (?:a )?sessao(?: de .+)?|sair da sessao|logout(?: (?:di|da) .+)?|esci dall'account|disconnetti|log (?:.+ )?uit|afmelden|wyloguj(?: sie)?(?::? .+)?|(?:.+ )?oturumu(?:nu)? kapat|c[iı]k[iı]s yap|завершить сеанс(?: .+)?|выйти из системы|выход из системы|вийти з системи|вийти з облікового запису(?: .+)?|вийти: .+|завершити сеанс(?: .+)?|تسجيل (?:ال)?خروج(?: .+)?|(?:.+ )?लॉग आउट(?: करें)?|साइन आउट(?: करें)?|退出登录.*|注销.*|登出.*|註銷.*|.*をログアウト|ログアウト|サインアウト|(?:.+ )?로그아웃))\z"#,
    ),
    (
        "lock",
        r#"\A(?:(?:lock(?: (?:the )?(?:screen|computer|pc))?|(?:bildschirm )?sperren|verrouiller(?: l'ecran)?|bloquear(?: (?:la |a |o )?(?:pantalla|tela|ecra))?|blocca(?: schermo)?|vergrendel(?:en)?(?: scherm)?|scherm vergrendelen|zablokuj(?: ekran)?|(?:ekran[iı] )?kilitle|заблокировать(?: экран)?|заблокувати(?: екран)?|замкнути екран|قفل(?: الشاشة)?|تأمين|(?:स्क्रीन )?लॉक(?: करें)?|锁定屏幕|鎖定螢幕|锁屏|锁定|鎖定|画面をロック|ロック|(?:화면 )?잠금))\z"#,
    ),
    (
        "sleep",
        r#"\A(?:(?:sleep|suspend|hibernate|ruhezustand|bereitschaft|energie sparen|standby|suspendre(?: l'activite)?|mettre en veille|veille(?: prolongee)?|reposo|repouso|suspender|hibernar|sospendi|sluimer(?:stand)?|slaapstand|uspij|hibernacja|uyut|uyku|режим сна|спящий режим|гибернация|режим сну|сплячий режим|заснути|سكون|السكون|[إا]سبات|स्लीप(?: करें)?|睡眠|休眠|待机|スリープ|休止状態|잠자기|절전))\z"#,
    ),
    (
        "restart",
        r#"\A(?:(?:restart(?: (?:the )?(?:computer|mac|pc))?|reboot|neustart|neu starten|redemarrer|reiniciar|riavvia(?: il sistema)?|herstart|opnieuw opstarten|uruchom ponownie|yeniden baslat|перезагрузить|перезагрузка|перезавантажити|перезапустити|[إا]عادة (?:ال)?تشغيل|रीस्टार्ट(?: करें)?|पुनः प्रारंभ करें|पुनरारंभ करें|重新启动|重启|重新開機|重新啟動|再起動|재시동|다시 시작|재시작))\z"#,
    ),
    (
        "shut down",
        r#"\A(?:(?:shut ?down|power off|turn off (?:the )?(?:computer|mac|pc)|ausschalten|herunterfahren|eteindre|arreter le systeme|apagar(?: (?:el )?equipo)?|desligar|spegni|arresta il sistema|zet uit|uitschakelen|wy[lł]acz|zamknij system|(?:sistemi|bilgisayar[iı]) kapat|выключить|завершение работы|завершить работу|вимкнути|завершити роботу|завершення роботи|[إا]يقاف (?:ال)?تشغيل|शट डाउन(?: करें)?|关机|關機|システム終了|シャットダウン|電源を切る|시스템 종료))\z"#,
    ),
    (
        "force quit",
        r#"\A(?:(?:force quit(?: .+)?|sofort beenden(?: .+)?|forcer (?:a )?quitter(?: .+)?|forcer la fermeture(?: .+)?|forzar (?:la )?salida(?: .+)?|forzar cierre|forcar (?:o )?(?:encerrar|encerramento|saida)(?: .+)?|uscita forzata(?: .+)?|forza uscita|forceer stop(?:pen)?(?: .+)?|geforceerd stoppen|wymus koniec(?: .+)?|zorla c[iı]k(?: .+)?|zorla kapat|завершить принудительно(?: .+)?|принудительно завершить(?: .+)?|примусово завершити(?: .+)?|завершити примусово(?: .+)?|فرض الإنهاء|فرض الانهاء|[إا]نهاء [إا]جباري|बलपूर्वक (?:बंद करें|छोड़ें)|फ़ोर्स क्विट|强制退出.*|強制結束.*|強制終了.*|강제 종료.*))\z"#,
    ),
];
const PC_TITLES_SRC: &[(&str, &str)] = &[
    (
        "log out",
        r#"\A(?:(?:sign ?(?:out|off)(?: .+)?|sair|выход|вийти|oturumu kapat))\z"#,
    ),
    (
        "shut down",
        r#"\A(?:(?:kapat|zamknij|afsluiten|arreter|desligar))\z"#,
    ),
];
const MAC_TITLES_SRC: &[(&str, &str)] = &[("sleep", r#"\A(?:(?:stop))\z"#)];
const ABOUT_THIS_MAC_SRC: &str = r#"\A(?:about this mac|uber diesen mac|a propos de ce mac|acerca de este mac|sobre este mac|informazioni su questo mac|over deze mac|ten mac\s*[-–—]\s*informacje|bu mac hakk[iı]nda|об этом mac|про цей mac|حول هذا (?:الـ ?)?mac|इस mac के बारे में|关于本机|關於這台 ?mac|このmacについて|이 mac에 관하여)\z"#;
const SYSTEM_DIALOG_SRC: &str = r#"\bare you sure you want to (?:shut down|restart|log out)\b[^?]*\b(?:computer|mac|now)\b|\bquit all (?:applications|apps) and log out\b|\bif you do nothing,? (?:the|your) (?:computer|system|mac) will\b|\bforce quit applications\b|\bselect (?:its|an app'?s?|the app'?s?) name and click force quit\b|\bdo you want to force .{1,80} to quit\b|mochtest du den computer jetzt (?:ausschalten|neu starten)|voulez-vous vraiment (?:eteindre|redemarrer) (?:l'ordinateur|votre ordinateur|ce mac)|seguro que quieres (?:apagar|reiniciar) (?:el ordenador|el equipo|tu mac)|apps sofort beenden|forcer (?:a )?quitter des applications"#;
const ID_SRC: &[(&str, &str)] = &[
    (
        "log out",
        r#"\A(?:(?:show |do )?(?:log ?out|log ?off)(?: (?:requested|request|panel|computer|now|immediately|application|applications|dialog|menu item|item|button))*)\z"#,
    ),
    (
        "lock",
        r#"\A(?:(?:show |do )?(?:lock ?screen|lock)(?: (?:requested|request|panel|computer|now|immediately|application|applications|dialog|menu item|item|button))*)\z"#,
    ),
    (
        "sleep",
        r#"\A(?:(?:show |do )?(?:sleep|suspend|hibernate)(?: (?:requested|request|panel|computer|now|immediately|application|applications|dialog|menu item|item|button))*)\z"#,
    ),
    (
        "restart",
        r#"\A(?:(?:show |do )?(?:restart|reboot)(?: (?:requested|request|panel|computer|now|immediately|application|applications|dialog|menu item|item|button))*)\z"#,
    ),
    (
        "shut down",
        r#"\A(?:(?:show |do )?(?:shut ?down|power ?off)(?: (?:requested|request|panel|computer|now|immediately|application|applications|dialog|menu item|item|button))*)\z"#,
    ),
    (
        "force quit",
        r#"\A(?:(?:show |do )?(?:force ?quit)(?: (?:requested|request|panel|computer|now|immediately|application|applications|dialog|menu item|item|button))*)\z"#,
    ),
];
const REQUEST_SRC: &[(&str, &str)] = &[
    (
        "log out",
        r#"\blog ?(?:out|off)\b|\bsign ?(?:out|off)\b|\b(?:log|sign) (?:me|us|him|her|them|\w+) (?:out|off)\b|\blogout\b|abmeld|auslogg|deconnect|fermer (?:la|ma) session|cerrar (?:la |mi )?sesion|cierra (?:la |mi )?sesion|(?:encerrar|encerre|terminar|termine) (?:a |minha )?sessao|\bsair d[aoe] (?:conta|sessao|windows|mac|sistema)|disconnett|esci dall|afmeld|\blog\b.*\buit\b|uitlog|wyloguj|oturum\w* kapat|c[iı]k[iı]s yap|выйти из (?:системы|аккаунта|учетной|учётной|профиля)|выход из (?:системы|аккаунта|учетной|учётной|профиля)|разлогин|завершить сеанс|вийти з (?:системи|облікового|акаунта|профілю)|вихід з (?:системи|облікового|акаунта|профілю)|завершити сеанс|تسجيل (?:ال)?خروج|سجل خروج|لوج اوت|लॉग आउट|लॉगआउट|साइन आउट|\blog ?out kar|退出登录|注销|登出|註銷|ログアウト|サインアウト|로그아웃"#,
    ),
    (
        "lock",
        r#"\block(?:s|ed|ing)?\b|\block ?screen\b|sperr|verrouill|bloque|blocca|blocc|vergrendel|zablokuj|blokuj|kilitle|заблок|блокир|замкн|قفل|اقفل|أقفل|تأمين|लॉक|\block kar|锁|鎖|ロック|잠금|잠가|잠궈|잠그"#,
    ),
    (
        "sleep",
        r#"\bsleep|\basleep\b|\bsuspend|\bhibernat|schlaf|ruhezustand|bereitschaft|standby|\bveille\b|\bsuspendre\b|reposo|repouso|\bdormir\b|hibern|sospend|sluimer|slaap|\buspij|\buspic|\buyu|\buyku|\bсон\b|\bсна\b|спящ|засн|усып|гибернац|\bсну\b|сплячий|приспа|سكون|[إا]سبات|نوم|स्लीप|सुला|睡眠|休眠|待机|スリープ|休止|잠자기|절전|재워"#,
    ),
    (
        "restart",
        r#"\brestart|\breboot|neustart|neu start|redemarr|reinici|riavvi|herstart|opnieuw opstart|uruchom ponownie|zrestartuj|restartuj|yeniden baslat|перезагру|перезапуст|ребут|перезавантаж|[إا]عادة (?:ال)?تشغيل|[أا]عد تشغيل|رستارت|रीस्टार्ट|पुनः प्रारंभ|पुनरारंभ|\brestart kar|重新启动|重启|重新開機|重新啟動|重開機|再起動|재시동|재부팅|재시작|다시 시작"#,
    ),
    (
        "shut down",
        r#"\bshut ?(?:it |the \w+ |my \w+ )?down\b|\bshutdown\b|\bpower (?:it |the \w+ |my \w+ )?(?:off|down)\b|\bturn (?:it |the \w+ |my \w+ )?off\b|\bswitch (?:it |the \w+ |my \w+ )?off\b|ausschalt|herunterfahr|abschalt|\bfahr\w* \w+ herunter|eteindre|eteins|arreter (?:l'ordinateur|le systeme|le mac|le pc)|\bapag|deslig|spegn|arresta|uitschakel|(?:computer|pc|mac|laptop) afsluit|\bsluit\b.*\b(?:computer|pc|mac|laptop)\b.*\baf\b|\bzet\b.*\buit\b|wy[lł]acz|zamknij system|(?:bilgisayar\w*|sistemi|pc\w*|mac\w*) kapat|выключ|заверш\w* работ|вимкн|заверш\w* робот|[إا]يقاف (?:ال)?تشغيل|[أا]وقف (?:ال)?تشغيل|[إا]طفاء|[أا]طفئ|शट डाउन|शटडाउन|बंद कर|\bshut ?down kar|关机|關機|关闭电脑|關閉電腦|システム終了|シャットダウン|電源を切|시스템 종료|전원 ?(?:을 )?끄|컴퓨터 ?(?:를 )?(?:종료|꺼)|맥 ?(?:을 )?(?:종료|꺼)"#,
    ),
    (
        "force quit",
        r#"\bforce[- ]?(?:quit|close|kill|stop)|\bforce \w+ to (?:quit|close)\b|\bkill\b|sofort beend|beenden erzwing|zwangsweise|forcer (?:a )?quitter|forcer la fermeture|forz\w* (?:la )?(?:salida|cierre|cerrar|chiusura|uscita)|forc\w* (?:o )?(?:encerr|saida|fecha)|uscita forzata|forceer|geforceerd|wymus|zorla|принудительн|примусов|убить|убей|فرض الإنهاء|فرض الانهاء|[إا]نهاء [إا]جباري|بالقوة|बलपूर्वक|फ़ोर्स क्विट|\bforce quit kar|强制退出|強制結束|强制关闭|強制關閉|強制終了|강제 종료|강제종료"#,
    ),
];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

fn found(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(true)
}

static TITLES: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| TITLES_SRC.iter().map(|(a, p)| (*a, re(p))).collect());
static PC_TITLES: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| PC_TITLES_SRC.iter().map(|(a, p)| (*a, re(p))).collect());
static MAC_TITLES: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| MAC_TITLES_SRC.iter().map(|(a, p)| (*a, re(p))).collect());
static ABOUT_THIS_MAC: LazyLock<Regex> = LazyLock::new(|| re(ABOUT_THIS_MAC_SRC));
static SYSTEM_DIALOG: LazyLock<Regex> = LazyLock::new(|| re(SYSTEM_DIALOG_SRC));
static IDS: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| ID_SRC.iter().map(|(a, p)| (*a, re(p))).collect());
static REQUESTS: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| REQUEST_SRC.iter().map(|(a, p)| (*a, re(p))).collect());
static WS_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));
static CAMEL_RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?<=[a-z0-9])(?=[A-Z])"));
static ID_SEP_RE: LazyLock<Regex> = LazyLock::new(|| re(r"[_\-.:\s]+"));

const MAC_CHORDS: &[(&[&str], &str)] = &[
    (&["control", "option", "cmd", "power"], "shut down"),
    (&["control", "option", "cmd", "eject"], "shut down"),
    (&["control", "cmd", "power"], "restart"),
    (&["control", "cmd", "eject"], "restart"),
    (&["option", "cmd", "power"], "sleep"),
    (&["option", "cmd", "eject"], "sleep"),
    (&["control", "shift", "power"], "sleep"),
    (&["control", "shift", "eject"], "sleep"),
    (&["control", "power"], "shut down"),
    (&["control", "eject"], "shut down"),
    (&["cmd", "shift", "q"], "log out"),
    (&["control", "cmd", "q"], "lock"),
    (&["cmd", "option", "escape"], "force quit"),
    (&["power"], "shut down"),
    (&["eject"], "shut down"),
];

const WINDOWS_CHORDS: &[(&[&str], &str)] = &[(&["cmd", "l"], "lock")];

const LINUX_CHORDS: &[(&[&str], &str)] = &[
    (&["cmd", "l"], "lock"),
    (&["control", "option", "l"], "lock"),
    (&["control", "option", "delete"], "log out"),
    (&["control", "option", "forwarddelete"], "log out"),
];

/// Each app name or bundle id as `SYSTEM_UI` lists them: lower case,
/// without a path or `.exe`.
pub fn host_names(apps: &[Option<&str>]) -> HashSet<String> {
    let mut out = HashSet::new();
    for a in apps.iter().flatten() {
        let trimmed = a.trim();
        if trimmed.is_empty() {
            continue;
        }
        let s = trimmed.to_lowercase().replace('\\', "/");
        let base = s.rsplit('/').next().unwrap_or(&s);
        out.insert(base.strip_suffix(".exe").unwrap_or(base).to_string());
    }
    out
}

pub fn system_host(apps: &[Option<&str>]) -> bool {
    host_names(apps)
        .iter()
        .any(|n| SYSTEM_UI.contains(&n.as_str()))
}

fn title_readings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for r in readings(text) {
        let replaced = r.replace('’', "\'").replace('_', " ");
        let collapsed = WS_RE.replace_all(&replaced, " ");
        let trimmed = collapsed.trim_matches(TRIM_CHARS);
        if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn is_menu_item(el: &Element) -> bool {
    let role = el
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    matches!(role.as_str(), "axmenuitem" | "menuitem" | "menu item")
        || el.get("layer").and_then(Value::as_str) == Some("menu")
}

/// Is an open menu on screen the Apple menu?
pub fn apple_menu(elements: &[&Element]) -> bool {
    for e in elements {
        if !is_menu_item(e) {
            continue;
        }
        if let Some(id) = e.get("id").and_then(Value::as_str)
            && id_action(id).is_some()
        {
            return true;
        }
        if let Some(title) = e.get("title").and_then(Value::as_str)
            && title_readings(title)
                .iter()
                .any(|r| found(&ABOUT_THIS_MAC, r))
        {
            return true;
        }
    }
    false
}

pub fn system_dialog(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let head: String = text.chars().take(600).collect();
    readings(&head).iter().any(|r| found(&SYSTEM_DIALOG, r))
}

/// May `el`'s title alone name a system item?
pub fn system_context(
    el: &Element,
    screen: &[&Element],
    platform: Platform,
    apps: &[Option<&str>],
) -> bool {
    if system_host(apps) {
        return true;
    }
    if platform == Platform::Macos && is_menu_item(el) {
        let mut all = Vec::with_capacity(screen.len() + 1);
        all.push(el);
        all.extend_from_slice(screen);
        if apple_menu(&all) {
            return true;
        }
    }
    for k in ["dialog", "layer", "context"] {
        if let Some(v) = el.get(k).and_then(Value::as_str)
            && system_dialog(v)
        {
            return true;
        }
    }
    for e in screen {
        for k in ["title", "value", "label", "dialog"] {
            if let Some(v) = e.get(k).and_then(Value::as_str)
                && system_dialog(v)
            {
                return true;
            }
        }
    }
    false
}

/// The system action a whole element title names on `platform`, or `None`.
pub fn title_action(title: &str, platform: Platform) -> Option<&'static str> {
    if title.trim().is_empty() || title.chars().count() > 120 {
        return None;
    }
    let reads = title_readings(title);
    for (action, pattern) in TITLES.iter() {
        if reads.iter().any(|r| found(pattern, r)) {
            return Some(*action);
        }
    }
    let extra = if platform != Platform::Macos {
        PC_TITLES.iter()
    } else {
        MAC_TITLES.iter()
    };
    for (action, pattern) in extra {
        if reads.iter().any(|r| found(pattern, r)) {
            return Some(*action);
        }
    }
    None
}

/// The system action an AX identifier or action selector names, or `None`.
pub fn id_action(ident: &str) -> Option<&'static str> {
    let trimmed = ident.trim();
    if trimmed.is_empty() || ident.chars().count() > 120 {
        return None;
    }
    let split = CAMEL_RE.replace_all(trimmed, " ");
    let spaced = ID_SEP_RE.replace_all(&split, " ");
    let folded = CaseMapper::new().fold_string(spaced.trim()).into_owned();
    for (action, pattern) in IDS.iter() {
        if found(pattern, &folded) {
            return Some(*action);
        }
    }
    None
}

/// The system action a key chord triggers on `platform`, or `None`.
pub fn chord_action(keys: &BTreeSet<String>, platform: Platform) -> Option<&'static str> {
    let table = match platform {
        Platform::Macos => MAC_CHORDS,
        Platform::Windows => WINDOWS_CHORDS,
        Platform::Linux => LINUX_CHORDS,
    };
    for (combo, action) in table {
        if combo.iter().all(|k| keys.contains(*k)) {
            return Some(*action);
        }
    }
    None
}

/// Does the user's own request name `action`?
pub fn request_names(request: &str, action: &str) -> bool {
    if request.trim().is_empty() {
        return false;
    }
    let Some((_, pattern)) = REQUESTS.iter().find(|(a, _)| *a == action) else {
        return false;
    };
    readings(request).iter().any(|r| found(pattern, r))
}
