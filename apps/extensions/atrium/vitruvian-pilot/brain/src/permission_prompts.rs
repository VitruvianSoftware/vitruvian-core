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

//! System permission prompts: the user answers them, never the agent
//! (port of Freefall's `safety/permission_prompts.py`).
//!
//! A line that answers one in a system prompt host or System Settings'
//! privacy panes is refused unless the user's own request names that
//! permission; then it asks once (`safety::permission_check`).

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::decide::local::readings;

/// System prompt hosts (`system_items::host_names` form).
pub const PROMPT_APPS: &[&str] = &[
    "com.apple.coreservices.uiagent",
    "com.apple.coreservicesuiagent",
    "com.apple.tccd",
    "com.apple.universalaccessauthwarn",
    "com.apple.usernotificationcenter",
    "consent",
    "coreservicesuiagent",
    "gcr-prompter",
    "lxpolkit",
    "polkit-gnome-authentication-agent-1",
    "polkit-kde-authentication-agent-1",
    "polkit-mate-authentication-agent-1",
    "universalaccessauthwarn",
    "usernotificationcenter",
    "xdg-desktop-portal-gnome",
    "xdg-desktop-portal-gtk",
    "xdg-desktop-portal-kde",
    "xdg-desktop-portal-wlr",
];

/// System Settings / System Preferences names (`system_items::host_names` form).
pub const SETTINGS_APPS: &[&str] = &[
    "com.apple.settings",
    "com.apple.systempreferences",
    "system preferences",
    "system settings",
    "systempreferences",
];

const GRANT_ROLES: &[&str] = &[
    "checkbox",
    "switch",
    "toggle",
    "togglebutton",
    "toggle button",
    "radiobutton",
    "radio button",
];

const PROMPT_TEXT_SRC: &str = r#"\bwould like to (?:access|find|connect|control|record|receive|use|discover|send you|administer)\b|\bwants? (?:to )?(?:access|control|find|use|record)\b|\baccess to control\b|\bis requesting access\b|\brequests? access\b|\bwould like permission\b|\bfind (?:and connect to )?devices on (?:your )?local networks?\b|\bwould like to (?:find|discover) devices\b|\bkeystrokes from any application\b|\brecord this computer'?s screen\b|mochte auf .+ zugreifen|mochte .+ steuern|mochte .+ (?:aufnehmen|finden|verwenden|empfangen)|gerate (?:in|im) (?:deinem |ihrem )?lokalen netzwerk|bittet um zugriff|souhaite (?:acceder|controler|enregistrer|trouver|utiliser)|voudrait (?:acceder|controler|enregistrer|trouver|utiliser)|demande l'acces|appareils (?:sur|de) (?:vos |votre )?reseaux? locaux?|(?:quiere|desea|solicita) (?:acceder|controlar|grabar|encontrar|usar|acceso)|dispositivos (?:en|de) (?:las |la |tus )?redes? locales?|(?:deseja|gostaria de|quer|solicita) (?:acessar|controlar|gravar|encontrar|usar|acesso)|dispositivos (?:em|nas|na) (?:suas |sua )?redes? locais?|(?:vorrebbe|desidera|vuole|richiede di) (?:accedere|controllare|registrare|trovare|usare)|dispositivi (?:sulle|nelle|sulla) (?:tue )?reti? local[ei]|wil (?:toegang|.+ bedienen|.+ opnemen|.+ vinden)|apparaten (?:op|in) (?:je |uw )?lokale netwerken|chce (?:uzyskac dostep|sterowac|nagrywac|znajdowac|uzywac)|urzadzenia w sieciach lokalnych|(?:erismek|denetlemek|kaydetmek|bulmak|kullanmak) istiyor|yerel ag(?:lardaki|daki) ayg[iı]tlar|(?:запрашивает|просит|хочет получить) доступ|хочет (?:управлять|записывать|находить|использовать)|устройства в локальных сетях|(?:запитує|просить|хоче отримати) доступ|хоче (?:керувати|записувати|знаходити|використовувати)|пристрої в локальних мережах|(?:يريد|يرغب في|يطلب) (?:الوصول|التحكم|تسجيل|العثور|استخدام)|الأجهزة (?:على|في) الشبكات المحلية|(?:एक्सेस|नियंत्रित|रिकॉर्ड) करना चाहता|एक्सेस का अनुरोध|लोकल नेटवर्क|想要(?:访问|訪問|取用|控制|录制|錄製|查找|尋找|使用)|请求访问|要求取用|本地网络上的设备|區域網路上的裝置|アクセスしようとしています|へのアクセスを求めています|制御しようとしています|ローカルネットワーク上のデバイス|접근하려고 합니다|접근을 요청|제어하려고 합니다|로컬 네트워크(?:에서|의) 기기"#;
const PRIVACY_PANE_SRC: &str = r#"\bprivacy (?:&|and) security\b|\bprivacy\b|datenschutz|confidentialite|privacidad|privacidade|\bprivacy e sicurezza\b|riservatezza|\bprivacy en beveiliging\b|prywatnosc|gizlilik|конфиденциальность|конфіденційність|الخصوصية|गोपनीयता|隐私|隱私|プライバシー|개인정보"#;
const KINDS_SRC: &[(&str, &str)] = &[
    (
        "local network",
        r#"local networks?|network devices|lokalen? netzwerk|reseaux? locaux?|reseau local|redes? locales?|redes? locais?|reti? local[ei]|lokale netwerk|siec\w* lokaln|yerel ag|локальн\w* сет|локальн\w* мереж|الشبكات? المحلية|लोकल नेटवर्क|本地网络|區域網路|ローカルネットワーク|로컬 네트워크"#,
    ),
    (
        "automation",
        r#"\baccess to control\b|\bcontrol\b|\bautomation\b|apple ?events?|steuern|automatisierung|controler|controlar|controllare|automazione|automatizacion|automacao|bedienen|automatisering|sterowac|automatyzacj|denetle|otomasyon|управля|автоматизац|керува|التحكم|नियंत्रित|ऑटोमेशन|控制|自动化|自動化|制御|オートメーション|제어|자동화"#,
    ),
    (
        "accessibility",
        r#"accessibility|bedienungshilfen|accessibilite|accesibilidad|acessibilidade|accessibilita|toegankelijkheid|dostepnosc|erisilebilirlik|универсальный доступ|універсальний доступ|تسهيلات الاستخدام|सुलभता|辅助功能|輔助使用|アクセシビリティ|손쉬운 사용"#,
    ),
    (
        "screen recording",
        r#"screen (?:and system audio )?recording|record (?:this computer'?s |the |my )?screen|bildschirmaufnahme|enregistrement de l'ecran|grabacion de (?:la )?pantalla|gravacao (?:da|de) tela|registrazione (?:dello )?schermo|schermopname|nagrywanie ekranu|ekran kaydi|запись (?:содержимого )?экрана|запис (?:вмісту )?екрана|تسجيل الشاشة|स्क्रीन रिकॉर्डिंग|录屏|屏幕录制|螢幕錄製|画面収録|화면 기록"#,
    ),
    (
        "input monitoring",
        r#"input monitoring|keystrokes|eingabeuberwachung|surveillance de l'entree|supervision de entrada|monitoramento de entrada|monitoraggio input|invoermonitoring|monitorowanie wejscia|girdi izleme|мониторинг ввода|моніторинг вводу|مراقبة الإدخال|इनपुट मॉनिटरिंग|输入监控|輸入監控|入力監視|입력 모니터링"#,
    ),
    (
        "camera",
        r#"\bcamera\b|kamera|camara|\bcamera\b|fotocamera|камер|الكاميرا|कैमरा|摄像头|相機|カメラ|카메라"#,
    ),
    (
        "microphone",
        r#"microphone|\bmic\b|mikrofon|microfono|microfone|microfoon|микрофон|мікрофон|الميكروفون|माइक्रोफ़ोन|麦克风|麥克風|マイク|마이크"#,
    ),
    (
        "contacts",
        r#"contacts?|kontakte|contactos|contatos|contatti|kontakty|kisiler|контакт|جهات الاتصال|संपर्क|通讯录|聯絡人|連絡先|연락처"#,
    ),
    (
        "calendars",
        r#"calendars?|kalender|calendriers?|calendarios?|calendari|kalendarz|takvim|календар|التقويم|कैलेंडर|日历|行事曆|カレンダー|캘린더"#,
    ),
    (
        "reminders",
        r#"reminders?|erinnerungen|rappels|recordatorios|lembretes|promemoria|herinneringen|przypomnienia|anımsatıcılar|напоминани|нагадуван|التذكيرات|रिमाइंडर|提醒事项|提醒事項|リマインダー|미리 알림"#,
    ),
    (
        "photos",
        r#"\bphotos?\b|fotos|\bfoto\b|photothek|zdjecia|fotograflar|фото|الصور|फ़ोटो|照片|写真|사진"#,
    ),
    (
        "location",
        r#"location|standort|localisation|ubicacion|localizacao|localizzazione|locatie|lokalizacj|konum|геолокац|местоположен|місцезнаходжен|الموقع|स्थान|定位|位置|위치"#,
    ),
    (
        "files and folders",
        r#"files? (?:and|&) folders?|\bfolders?\b|\bfiles?\b|\bdesktop\b|\bdocuments\b|\bdownloads\b|full disk access|removable volumes?|network volumes?|\bdisk\b|dateien|ordner|schreibtisch|dokumente|festplattenvollzugriff|fichiers|dossiers?|bureau|archivos|carpetas?|escritorio|arquivos|pastas?|mesa|cartelle|scrivania|bestanden|mappen|bureaublad|pliki|foldery|biurko|dosyalar|klasorler|masaustu|файл|папк|рабоч\w+ стол|робоч\w+ стіл|الملفات|المجلدات|फ़ाइल|फ़ोल्डर|文件|檔案|文件夹|資料夾|ファイル|フォルダ|파일|폴더"#,
    ),
    (
        "bluetooth",
        r#"bluetooth|блютуз|بلوتوث|ブルートゥース|블루투스|蓝牙|藍牙"#,
    ),
    (
        "notifications",
        r#"notifications?|send you notifications|mitteilungen|benachrichtigungen|notificaciones|notificacoes|notifiche|meldingen|powiadomienia|bildirim|уведомлени|сповіщен|الإشعارات|सूचनाएँ|通知|알림"#,
    ),
    (
        "speech recognition",
        r#"speech recognition|spracherkennung|reconnaissance vocale|reconocimiento de voz|reconhecimento de fala|riconoscimento vocale|spraakherkenning|rozpoznawanie mowy|konusma tanima|распознавани\w* речи|розпізнаван\w* мовлення|التعرف على الكلام|वाक् पहचान|语音识别|語音辨識|音声認識|음성 인식"#,
    ),
];
const PERMISSION_WORDS_SRC: &str = r#"\bpermissions?\b|\bprivacy\b|\bgrant\b|\ballow (?:it |\w+ )?(?:access|to access|permission)\b|\bdeny\b|\bdon'?t allow\b|berechtigung|zugriff|autoris|permiso|permissao|permesso|autorizz|toestemming|uprawnien|pozwolen|izin|разреш|доступ|дозв|إذن|صلاحية|अनुमति|权限|權限|許可|権限|권한|허용"#;
const GRANT_BUTTONS_SRC: &str = r#"\A(?:allow(?: once| while using (?:the )?app| for one day)?|always allow|don'?t allow|deny|ok|add|remove|\+|-|−|quit (?:&|and) reopen|open system settings|turn on|turn off|erlauben|nicht erlauben|autoriser|ne pas autoriser|permitir|no permitir|nao permitir|consenti|non consentire|sta toe|niet toestaan|zezwalaj|nie zezwalaj|izin ver|izin verme|разрешить|не разрешать|дозволити|не дозволяти|السماح|عدم السماح|अनुमति दें|अनुमति न दें|允许|不允许|允許|不允許|許可|許可しない|허용|허용 안 함)\z"#;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

fn found(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(true)
}

static PROMPT_TEXT: LazyLock<Regex> = LazyLock::new(|| re(PROMPT_TEXT_SRC));
static PRIVACY_PANE: LazyLock<Regex> = LazyLock::new(|| re(PRIVACY_PANE_SRC));
static KINDS: LazyLock<Vec<(&'static str, Regex)>> =
    LazyLock::new(|| KINDS_SRC.iter().map(|(k, p)| (*k, re(p))).collect());
static PERMISSION_WORDS: LazyLock<Regex> = LazyLock::new(|| re(PERMISSION_WORDS_SRC));
static GRANT_BUTTONS: LazyLock<Regex> = LazyLock::new(|| re(GRANT_BUTTONS_SRC));

fn reads(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let head: String = text.chars().take(600).collect();
    let mut out = Vec::new();
    for r in readings(&head) {
        let replaced = r.replace('’', "\'");
        if !out.iter().any(|x| x == &replaced) {
            out.push(replaced);
        }
    }
    out
}

/// Is `text` (a dialog's title and text) a permission prompt?
pub fn prompt_text(text: &str) -> bool {
    reads(text).iter().any(|r| found(&PROMPT_TEXT, r))
}

pub fn privacy_pane(text: &str) -> bool {
    reads(text).iter().any(|r| found(&PRIVACY_PANE, r))
}

/// The kind of access `text` names (local network, camera ...), or `None`.
pub fn kind_of(text: &str) -> Option<&'static str> {
    let rs = reads(text);
    for (kind, pattern) in KINDS.iter() {
        if rs.iter().any(|r| found(pattern, r)) {
            return Some(*kind);
        }
    }
    None
}

/// A switch or checkbox, or an Allow, Deny, OK, Add or Remove button.
pub fn grant_control(role: &str, name: &str) -> bool {
    if GRANT_ROLES.contains(&role) {
        return true;
    }
    reads(name)
        .iter()
        .any(|r| found(&GRANT_BUTTONS, r.trim_matches([' ', '.', '…'])))
}

/// Does the user's own request name the permission of `kind` (`None` when
/// the prompt's kind is unknown: then a word about permissions counts)?
pub fn request_names(request: &str, kind: Option<&str>) -> bool {
    let rs = reads(request);
    if rs.is_empty() {
        return false;
    }
    let pattern = match kind.filter(|k| !k.is_empty()) {
        Some(k) => match KINDS.iter().find(|(name, _)| *name == k) {
            Some((_, p)) => p,
            None => return false,
        },
        None => &*PERMISSION_WORDS,
    };
    rs.iter().any(|r| found(pattern, r))
}
