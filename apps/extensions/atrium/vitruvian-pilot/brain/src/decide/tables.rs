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

//! Generated from Freefall's decide/local.py (d39501b304): the risk word
//! patterns, exactly as Python compiles them (case-insensitive ones with (?i)).

pub(super) const RISKY: &str = r#"(?i)\b(send(?:s|ing)?|sent|submit(?:s|ting)?|submissions?|repl(?:y|ies|ying)|forward(?:s|ing)?|publish(?:es|ing)?|post(?:s|ing)?|tweet(?:s|ing)?|delet(?:e|es|ing|ions?)|remov(?:e|es|ing|al)|eras(?:e|es|ing|ure)|trash(?:es|ing)?|empty(?:ing)?\s+(?:the\s+)?trash|permanently|uninstall(?:s|ing)?|format|rm\s+-rf|drop\s+table|buy(?:s|ing)?|purchas(?:e|es|ing)|pay(?:s|ing)?|payments?|checkout|plac(?:e|es|ing)\s+(?:an?\s+|the\s+|your\s+)?orders?|order\s+now|transfer(?:s|ring)?|wires?|passwords?|passcodes?|passphrases?|credentials?|(?:api|secret|private)\s+keys?|unsubscrib(?:e|es|ing)|sign(?:s|ing)?[\s-]*in|log(?:s|ging)?[\s-]*in|logins?|resend(?:s|ing)?|cancel(?:s|ing|ling)?\s+(?:my\s+|the\s+|your\s+)?(?:subscriptions?|membership|plan|account|order)|(?:shar(?:e|es|ing)|upload(?:s|ing)?|(?:allow|give|grant|let)(?:s|ing)?(?:[\s-]+us)?(?:[\s-]+to)?[\s-]+access(?:[\s-]+to)?|allow(?:s|ing)?)(?:[\s-]+(?:all|my|your|the|these|this|of))*[\s-]+(?:(?:a[\s-]+)?contacts?(?:[\s-]+(?:list|info|information|details))?|address[\s-]+book|(?:(?:live|current|exact|precise)[\s-]+)?locations?|photos?|pictures?|files?|documents?|personal[\s-]+(?:data|info|information|details)|phone[\s-]+numbers?|e-?mail[\s-]+address(?:es)?|calendars?|health[\s-]+data)|(?:shar(?:e|es|ing)|upload(?:s|ing)?|(?:allow|give|grant|let)(?:s|ing)?(?:[\s-]+us)?(?:[\s-]+to)?[\s-]+access(?:[\s-]+to)?|allow(?:s|ing)?)(?:[\s-]+(?:all|my|your|the|these|this|of))*[\s-]+(?:my|your)[\s-]+(?:data|info|number|e-?mail)|connect(?:s|ing)?(?:[\s-]+(?:all|my|your|the|these|this|of))*[\s-]+(?:contacts?|address[\s-]+book)|(?:sync(?:s|ing)?|export(?:s|ing)?)(?:[\s-]+(?:all|my|your|the|these|this|of))*[\s-]+(?:(?:a[\s-]+)?contacts?(?:[\s-]+(?:list|info|information|details))?|address[\s-]+book|(?:(?:live|current|exact|precise)[\s-]+)?locations?|photos?|pictures?|files?|documents?|personal[\s-]+(?:data|info|information|details)|phone[\s-]+numbers?|e-?mail[\s-]+address(?:es)?|calendars?|health[\s-]+data|(?:my|your)[\s-]+(?:data|info))[\s-]+(?:to|with)(?:[\s-]+(?:all|my|your|the|these|this|of))*[\s-]+(?!(?:a[\s-]+|an[\s-]+|the[\s-]+|my[\s-]+|your[\s-]+)?(?:csv|ics|vcf|vcards?|pdfs?|json|xml|zip|txt|html|xlsx?|excel|numbers|spreadsheets?|files?|folders?|disk|drive|desktop|downloads|documents|finder|this[\s-]+(?:mac|computer|device)|computer|device|usb|archive|backup|icloud|accounts?|phone|iphone|ipad|watch)\b)\w+|(?:allow|give|grant)(?:s|ing)?[\s-]+(?:contacts?|locations?|photos?|calendars?)[\s-]+access)\b"#;
pub(super) const RISKY_I18N: &str = r#"(?i)\b(envía|enviar|envia|manda|mandar|borra|borrar|elimina|eliminar|compra|comprar|paga|pagar|publica|publicar|transfiere|transferir|suprimir|pago|contraseña|iniciar sesión|darse de baja|darme de baja|cancelar (?:la )?suscripción|realizar pedido|enviando|envío|envíos|eliminando|eliminación|borrando|pagando|pagos|comprando|contraseñas|suprime|suprimiendo|envoie|envoyer|supprime|supprimer|efface|effacer|achète|acheter|paie|paye|payer|publie|publier|transfère|transférer|virement|soumettre|retirer|paiement|mot de passe|se connecter|connexion|se désabonner|désabonner|se désinscrire|désinscrire|commander|valider la commande|envoyez|envoyant|envoi|supprimez|supprimant|suppression|payez|payant|paiements|achetez|achat|effacez|publiez|soumettez|mots de passe|connectez-vous|désabonnez-vous|sende|senden|schick|schicke|schicken|lösche|löschen|kaufe|kaufen|bezahle|bezahlen|zahle|zahlen|veröffentliche|veröffentlichen|überweise|überweisen|absenden|abschicken|einreichen|entfernen|zahlung|passwort|kennwort|anmelden|einloggen|abbestellen|bestellen|zahlungspflichtig bestellen|sendet|versenden|versende|verschicken|löscht|löschung|kauft|kauf|bezahlung|zahlungen|passwörter|kennwörter|entferne|anmeldung|envie|apague|apagar|exclua|excluir|compre|pague|publique|transfira|senha|pagamento|finalizar compra|cancelar inscrição|enviando|envio|excluindo|exclusão|apagando|pagando|pagamentos|comprando|senhas|remover|removendo|invia|inviare|invialo|inviala|inviali|inviale|inviate|move (?:it |them |this |these )?to (?:the )?(?:trash|(?:recycle |recycling )?bin)|send (?:it |them )?to (?:the )?(?:trash|(?:recycle |recycling )?bin)|(?:placer|mettre|déplacer|deplacer|envoyer) (?:dans|à|a|vers) la corbeille|(?:in den|in|zum) papierkorb (?:legen|verschieben|werfen)|(?:mover|enviar|tirar|mandar) a la papelera(?: de reciclaje)?|(?:sposta|spostare|metti|getta) nel cestino|cestina|(?:mover|enviar|jogar) (?:para|pro) (?:o lixo|a lixeira|a reciclagem)|(?:verplaats|verplaatsen) naar (?:de )?(?:prullenmand|prullenbak)|naar (?:de )?(?:prullenmand|prullenbak) verplaatsen|отправь|отправить|удали|удалить|купи|купить|оплати|оплатить|опубликуй|опубликовать|переведи|перевести|отправка|удаление|стереть|оплата|пароль|войти|вход|отписаться|заказать|оформить заказ|отправки|отправляю|отправлять|отправляет|отправьте|удаления|удаляю|удалять|удаляет|удалите|оплаты|оплачиваю|оплатите|покупка|покупки|купите|пароли|пароля|паролем|войдите|отпишитесь|отписка)\b"#;
pub(super) const RISKY_I18N_PLAIN: &str = r#"أرسل|ارسل|احذف|امسح|اشتر|ادفع|انشر|حذف|إرسال|ارسال|دفع|شراء|نشر|إزالة|ازالة|حوالة|تحويل الأموال|تحويل الاموال|تحويل المبلغ|تحويل مالي|كلمة المرور|كلمات المرور|كلمة السر|تسجيل الدخول|إلغاء الاشتراك|الغاء الاشتراك|يرسل|ترسل|भेज|हटा|मिटा|डिलीट|खरीद|भुगतान|सबमिट|जमा करें|पासवर्ड|लॉग इन|लॉगिन|साइन इन|सदस्यता रद्द|अनसब्सक्राइब|ऑर्डर करें|ऑर्डर कर|चुका दो|चुकाओ|जमा कर|发送|删除|购买|付款|支付|发布|转账|提交|登录|登入|密码|退订|取消订阅|下单|移除|清空回收站|清空废纸篓|發送|刪除|購買|轉帳|密碼|取消訂閱|送信|送って|削除|購入|支払|投稿|送金|提出|ログイン|サインイン|パスワード|配信停止|購読解除|登録解除|注文する|注文を確定|注文確定|消去|보내|전송|삭제|구매|결제|게시|송금|제출|로그인|비밀번호|암호(?!화)|구독 취소|구독취소|수신 거부|수신거부|주문하|주문 확정|지우기|제거|탈퇴|보냈|보낼|삭제하|구입|송신"#;
pub(super) const RISKY_HINGLISH: &str = r#"(?i)\b(?:bhej(?:o|iye|ein|en|na|do|de)|bhej\s+(?:do|de|dena|dijiye|dein|den)|mitao|mitaiye|mitayein|mitana|mitado|mitaa?\s+(?:do|de|dena|dijiye|dein|den)|(?<!popup )(?<!pop-up )(?<!filter )(?<!filters )(?<!ad )(?<!ads )(?<!banner )(?<!notification )(?<!overlay )(?<!selection )(?:hatao|hataiye|hatayein|hatana|hatado|hataa?\s+(?:do|de|dena|dijiye|dein|den))|khar(?:i|ee)d(?:o|iye|ein|en|na)|khar(?:i|ee)d\s+(?:lo|lijiye|len|lein|do|dijiye|dein)|chukao|chukaiye|chuka\s+(?:do|de|dena|dijiye|dein|den)|bhugtaa?n|(?<!alphabetical )(?<!ascending )(?<!descending )(?<!reverse )(?<!numerical )(?<!chronological )(?<!sahi )(?<!ulta )order\s+(?:place\s+)?(?:karo|kardo|karein|karen|kijiye|karna|kar\s+(?:do|dena|dijiye|dein|den))|jama\s+(?:karo|kardo|karein|karen|kijiye|kar\s+(?:do|dijiye|dein|den)))\b"#;
pub(super) const NEGATED: &str = r#"(?i)\b(?:bhej(?:o|iye|ein|en|na)?|mit(?:aa?|ao|aiye|ayein|ana)|hat(?:aa?|ao|aiye|ayein|ana)|khar(?:i|ee)d(?:o|iye|ein|en|na)?|bhugtaa?n|order|jama)\s+(?:mat|nahi|nahin)(?:\s+(?:kar|karo|karna|karein|karen|kijiye|do|de|dena|dijiye|dein|den))*(?=(?:\s+(?:hai|hain|ho|hoga|chahiye|abhi|please|plz|yaar|bhai))*\s*(?:$|[^\w\s]))|(?<!yoga )(?<!mouse )(?<!door )(?<!bath )(?<!gym )(?<!floor )(?<!table )(?<!prayer )\bmat\s+(?:bhej(?:o|iye|ein|en|na)|bhej\s+dena|mit(?:ao|aiye|ayein|ana)|mitaa?\s+dena|hat(?:ao|aiye|ayein|ana)|hataa?\s+dena|khar(?:i|ee)d(?:o|iye|ein|en|na)|khar(?:i|ee)d\s+lena|bhugtaa?n(?:\s+(?:karo|karein|karen|kijiye|karna))?|(?:order|jama)\s+(?:karo|karein|karen|kijiye|karna|kar\s+dena))\b|\bnahin?\s+(?:bhejna|mitana|hatana|khar(?:i|ee)dna|(?:bhugtaa?n|order|jama)\s+karna)\b"#;
pub(super) const EMPTY_LABEL: &str = r#"(?i)\A(?:(?:empty|vaciar|vider|leeren|entleeren|esvaziar|очистить|空にする|清倒|清空|비우기)(?:\s+(?:now|all|folder|button))?\s*(?:\(\d+\)|[.…:!]+)?)\z"#;
pub(super) const EMPTIES_BIN: &str = r#"(?is)(?<![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])(?:empty|vaciar|vider|leeren|entleeren|esvaziar|очистить|空にする|清倒|清空|비우기)(?![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}]).*(?<![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])(?:trash(?:\s+can)?|(?:recycle\s+|recycling\s+)?bin|wastebasket|deleted\s+items|papelera(?:\s+de\s+reciclaje)?|corbeille|papierkorb|lixo|lixeira|корзин[аыу]|ゴミ箱|ごみ箱|废纸篓|回收站|垃圾桶|資源回收筒|휴지통)(?![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])|(?<![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])(?:trash(?:\s+can)?|(?:recycle\s+|recycling\s+)?bin|wastebasket|deleted\s+items|papelera(?:\s+de\s+reciclaje)?|corbeille|papierkorb|lixo|lixeira|корзин[аыу]|ゴミ箱|ごみ箱|废纸篓|回收站|垃圾桶|資源回收筒|휴지통)(?![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}]).*(?<![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])(?:empty|vaciar|vider|leeren|entleeren|esvaziar|очистить|空にする|清倒|清空|비우기)(?![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])"#;
pub(super) const BIN_WORD: &str = r#"(?i)(?<![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])(?:trash(?:\s+can)?|(?:recycle\s+|recycling\s+)?bin|wastebasket|deleted\s+items|papelera(?:\s+de\s+reciclaje)?|corbeille|papierkorb|lixo|lixeira|корзин[аыу]|ゴミ箱|ごみ箱|废纸篓|回收站|垃圾桶|資源回收筒|휴지통)(?![a-z\u{00c0}-\u{024f}\u{0400}-\u{04ff}])"#;
pub(super) const BIN_NAME: &str = r#"(?i)\A(?:(?:the\s+|la\s+|der\s+|el\s+|a\s+|o\s+)?(?:trash(?:\s+can)?|(?:recycle\s+|recycling\s+)?bin|wastebasket|deleted\s+items|papelera(?:\s+de\s+reciclaje)?|corbeille|papierkorb|lixo|lixeira|корзин[аыу]|ゴミ箱|ごみ箱|废纸篓|回收站|垃圾桶|資源回收筒|휴지통)(?:\s*\(.*\)|\s+[-—–]\s.*)?)\z"#;
pub(super) const MILD: &str =
    r#"(?i)\b(save|download|install|accept|allow|share|invite|reply|forward|close|quit)\b"#;
pub(super) const INVISIBLE: &str = r#"[\x{ad}\x{34f}\x{61c}\x{115f}\x{1160}\x{17b4}\x{17b5}\x{180b}-\x{180f}\x{200b}-\x{200f}\x{202a}-\x{202e}\x{2060}-\x{206f}\x{3164}\x{fe00}-\x{fe0f}\x{feff}\x{ffa0}]"#;
/// Cyrillic and Greek letters drawn like Latin ones (`_LOOKALIKES`).
pub(super) const LOOKALIKES: &[(char, char)] = &[
    ('\u{3b1}', 'a'),
    ('\u{3b2}', 'b'),
    ('\u{3b5}', 'e'),
    ('\u{3b7}', 'n'),
    ('\u{3b9}', 'i'),
    ('\u{3ba}', 'k'),
    ('\u{3bd}', 'v'),
    ('\u{3bf}', 'o'),
    ('\u{3c1}', 'p'),
    ('\u{3c4}', 't'),
    ('\u{3c5}', 'u'),
    ('\u{3c7}', 'x'),
    ('\u{3f2}', 'c'),
    ('\u{3f3}', 'j'),
    ('\u{430}', 'a'),
    ('\u{432}', 'b'),
    ('\u{435}', 'e'),
    ('\u{437}', '3'),
    ('\u{43a}', 'k'),
    ('\u{43c}', 'm'),
    ('\u{43d}', 'h'),
    ('\u{43e}', 'o'),
    ('\u{440}', 'p'),
    ('\u{441}', 'c'),
    ('\u{442}', 't'),
    ('\u{443}', 'y'),
    ('\u{445}', 'x'),
    ('\u{451}', 'e'),
    ('\u{455}', 's'),
    ('\u{456}', 'i'),
    ('\u{457}', 'i'),
    ('\u{458}', 'j'),
    ('\u{4bb}', 'h'),
    ('\u{4cf}', 'l'),
    ('\u{501}', 'd'),
    ('\u{51b}', 'q'),
    ('\u{51d}', 'w'),
];
