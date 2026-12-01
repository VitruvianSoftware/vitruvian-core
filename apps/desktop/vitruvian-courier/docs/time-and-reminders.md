# Times, snoozing and label hours

Status: shipped (batch 8).

You can type a time in plain words. You can snooze a chat. You can clear every reminder at once. You can give a label working hours.

## Type a time in words

Remind Me, Send Later and Snooze each have a text box that says "When? (try typing something like "tomorrow at 9")". Type when you mean. You don't need the calendar.

Try "tomorrow at 9", "monday morning", "in 2 hours" or "next friday 5pm". A line under the box shows the time Courier understood, such as "Mon, Dec 1, 9:00 AM". Press Return to confirm. The usual presets are still there.

- Morning is 9:00 AM, afternoon is 1:00 PM, evening is 6:00 PM and tonight is 8:00 PM.
- "In 30 minutes", "in 2 hours", "in 3 days" and "in 2 weeks" work. So do "noon" and "midnight".
- "Next friday" is the Friday of next week.
- An hour with no am or pm is guessed: 1 to 6 is the afternoon, 7 to 11 is the morning.

What it won't do:
- A bare time that has gone today ("9", "at 3", "noon") means tomorrow.
- A time with a date or a part of the day in it is never moved. "Today at 9" after 9, "tonight" after 8 PM, "yesterday" and "last friday" all say "That time has passed. Choose a later one." Return does nothing.
- The time must be at least a minute away and no more than five years away.
- If Courier can't read it, the line says "Couldn't understand that".

## Snooze a chat

Snooze takes a chat out of your inbox and keeps it quiet. It makes no sound, no notification and no badge. Dock and menu bar counts leave it out too. A new message does not wake it.

To snooze, do any one of these:
- Right-click the chat and choose **Snooze…**.
- Choose **Chat ▸ Snooze…** in the menu bar.
- Click the moon button in the bar that shows when you select chats.
- Open the command bar and type "Snooze".

Pick **In an Hour**, **This Evening**, **Tomorrow Morning** or **Next Week**, or type a time. Snooze has no keyboard shortcut.

When the time comes, the chat goes back to the top of your inbox as unread. Its line says "Back from snooze", and you get a notification.

Open **Snoozed** (the command bar's "Show snoozed chats" also gets you there) to see what is snoozed. While snoozed, the chat line says "Snoozed until …". Choose **Unsnooze** to bring one back early. Snoozed chats still show up in search and the command bar, marked "Snoozed". Snoozes survive a restart.

Limit: a snooze is kept on this Mac only. Your other devices and the chat network don't know about it.

## Dismiss all reminders

When reminders pile up, clear them in one go. Use the **Dismiss All Reminders** button in the Reminders view, **Chat ▸ Dismiss All Reminders…**, or "Dismiss all reminders" in the command bar.

Courier asks first, for example "Dismiss 6 reminders?". Confirm and every reminder is cleared. A toast offers **Undo**, which puts them all back, including ones that had already fired. If there is nothing to dismiss you hear a beep.

## Label hours and Away

A label can have working hours. Right-click the label in the space bar, choose **Edit Label…**, then find **Schedule**.

- **Active hours:** choose the days, and a from and a to time. Outside those hours, the label's chats stay quiet.
- **Away:** keeps the label quiet until you turn it off.
- **Mentions notify while away:** on by default. An @-mention of you still gets through.

Quiet chats still arrive. They just make no sound and no notification. While a label is outside its hours or set to Away, an "Away" chip shows on it in the space bar.

If a chat has several labels, it is quiet when any one of them is quiet. An @-mention gets through only if every quiet label allows mentions.

Schedules are kept on this Mac only.
