# Calls, people and contact cards

Status: shipped (batch 8).

## Incoming-call banner

Courier can't answer calls. It can tell you one is ringing and send you to the app that can.

When a call rings, a banner appears at the top of the window with the caller's picture and "Ana is calling on WhatsApp". Group chats show the person who started the call.

- **Open WhatsApp to answer** opens the network's app. If the app isn't installed, it opens the network's website. Signal has no website, so it takes you to the chat instead.
- **Dismiss** closes the banner.

The banner goes away on its own after 30 seconds. It also goes away when the chat gets a notice that the call was missed, ended, declined or dropped.

Which networks it works for: **WhatsApp, Signal and Telegram.** Their bridges tell Courier when a call rings. No other network does. Messenger can be opened from a banner but doesn't send ringing notices today, so you won't see one for it.

When you won't see it:
- The call is old. Only calls that rang since Courier started (with a minute's grace) count. History that loads later never makes a banner.
- The chat is muted, or you are looking at it. The banner follows your notification settings.
- Courier is not the window in front. The banner shows in the key window only.

## Call from a person's card

In a one-to-one chat, the person's hover card and the chat info pane (Contact box) have a **Call** button. Its menu has:

- **Call Ana**: a phone call, through your iPhone or FaceTime. Needs a phone number.
- **FaceTime**: needs a phone number or an email address.
- **FaceTime Audio**: needs a phone number or an email address.

Items appear only when Courier knows the number or address. With neither, there is no Call button. Courier doesn't place the call itself. It hands it to macOS.

## "Has notifications silenced" notice

In a one-to-one chat, a line above the message box can say "Ana has notifications silenced". It means they have Do Not Disturb or a snooze on, so your message won't make a sound for them.

This is **Slack only.** Courier reads it from Slack's Do Not Disturb and snooze settings. No other network tells Courier this, so you never see it there. It is not shown in groups.

There is no "Notify Anyway" button. Slack gives no way to send a message past someone's Do Not Disturb, so the notice only warns you.

Courier asks Slack when you open a Slack chat, when Courier reconnects, and when its window comes forward. Each person is asked at most once every five minutes. If Slack doesn't answer, nothing is shown.

## Send a contact card

In a chat, click **+** and choose **Send Contact…**, or choose **Message ▸ Send Contact…**. There is no keyboard shortcut. Pick someone in the Contacts window that opens. Courier sends them as a contact file (.vcf).

The card shares their name, phone numbers, emails, addresses, birthday and photo. The draft chip tells you what is being shared.

It is offered only in chats that can take files.

Contacts permission: the picker is macOS's own and needs no permission. macOS asks to let Courier read your Contacts only if the contact you chose has to be read again to build the file.

When someone sends you a contact file, it shows as a card with their name, company, phone numbers and emails, and an **Add to Contacts** button.
