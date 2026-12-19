// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// MessageActions.available: what a message offers in its chat, from the chat's features (room.features), and why
/// an action is greyed. The features here are the ones each network's bridge advertises (the plan's action table);
/// all data is made up.
final class ChatFeaturesTests: XCTestCase {
    private let me = Timeline.meUserID
    private let english = Locale(identifier: "en_US")
    /// When the messages were sent.
    private let sentAt: Int64 = 1_760_600_000_000

    // MARK: - Fixtures

    private var whatsApp: ChatFeatures {
        ChatFeatures(reply: true, edit: true, editMaxAgeMS: 15 * 60 * 1000, unsend: true,
                     unsendMaxAgeMS: 2 * 24 * 3600 * 1000, poll: PollFeatures(maxOptions: 12, optionMaxLength: 100),
                     formatting: [.bold, .italic, .strikethrough, .code, .pre, .blockquote, .bulletList, .orderedList,
                                  .link, .mention],
                     maxTextLength: 65536, source: .stored)
    }

    private var signal: ChatFeatures {
        ChatFeatures(reply: true, edit: true, editMaxAgeMS: 24 * 3600 * 1000, editMaxCount: 10, unsend: true,
                     unsendMaxAgeMS: 24 * 3600 * 1000, source: .stored)
    }

    private var googleMessagesRCS: ChatFeatures {
        ChatFeatures(reply: true, edit: false, unsend: false, deleteReachesPhone: true, source: .stored)
    }

    private var googleMessagesSMS: ChatFeatures {
        ChatFeatures(reply: false, thread: false, edit: false, unsend: false, deleteReachesPhone: true, source: .stored)
    }

    private var slack: ChatFeatures {
        ChatFeatures(reply: false, thread: true, replyIsThread: true, edit: true, unsend: true, mentionRoom: true,
                     source: .stored)
    }

    private func json(_ text: String) -> JSONValue {
        try! JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))
    }

    /// One message as the timeline shows it.
    private func message(_ id: String = "$1", mine: Bool = true, body: String = "Lunch at noon?",
                         msgtype: String = "m.text", extra: String = "", status: EventStatus = .sent,
                         reason: String = "", bookmarked: Bool = false, more: [Event] = []) -> TimelineMessage {
        let encoded = String(decoding: try! JSONEncoder().encode(body), as: UTF8.self)
        let event = Event(eventID: id, roomID: "!room", sender: mine ? me : "@ann:example.test",
                          senderName: mine ? "me" : "Ann", mine: mine, type: "m.room.message",
                          content: json(#"{"msgtype":"\#(msgtype)","body":\#(encoded)\#(extra)}"#), ts: sentAt, seq: 1,
                          status: status, statusReason: reason, bookmarked: bookmarked)
        let items = Timeline.build(events: [event] + more, me: me, now: date(after: 0))
        for case let .message(shown) in items where shown.id == id { return shown }
        fatalError("no message \(id)")
    }

    private func date(after millis: Int64) -> Date {
        Date(timeIntervalSince1970: Double(sentAt + millis) / 1000)
    }

    private func available(_ message: TimelineMessage, _ features: ChatFeatures, network: String,
                           after millis: Int64 = 60_000, isDirect: Bool = true, networkRunning: Bool = false)
        -> (actions: [MessageAction], unavailable: [Unavailable]) {
        MessageActions.available(for: message, in: features, network: network, now: date(after: millis),
                                 locale: english, isDirect: isDirect, networkRunning: networkRunning)
    }

    private func reason(_ action: MessageAction, in result: (actions: [MessageAction], unavailable: [Unavailable]))
        -> String? {
        result.unavailable.first { $0.action == action }?.reason
    }

    // MARK: - The tests

    func testWhatsAppEditGreysAfter15Minutes() {
        let mine = message()
        let early = available(mine, whatsApp, network: "whatsapp", after: 15 * 60 * 1000)
        XCTAssertTrue(early.actions.contains(.edit), "at 15 minutes exactly it can still be edited")
        XCTAssertNil(reason(.edit, in: early))

        let late = available(mine, whatsApp, network: "whatsapp", after: 15 * 60 * 1000 + 1)
        XCTAssertFalse(late.actions.contains(.edit))
        XCTAssertEqual(reason(.edit, in: late), "WhatsApp only lets you edit for 15 minutes")
        XCTAssertTrue(late.actions.contains(.unsend), "unsend has two days")

        let days = available(mine, whatsApp, network: "whatsapp", after: 3 * 24 * 3600 * 1000)
        XCTAssertFalse(days.actions.contains(.unsend))
        XCTAssertEqual(reason(.unsend, in: days), "WhatsApp only lets you unsend for 2 days")

        // Signal counts edits too: ten live edits is the most.
        let edits = (1 ... 10).map { index in
            Event(eventID: "$e\(index)", roomID: "!room", sender: me, senderName: "me", mine: true,
                  type: "m.room.message",
                  content: json(#"{"msgtype":"m.text","body":"* v\#(index)","m.new_content":{"msgtype":"m.text","body":"v\#(index)"},"m.relates_to":{"rel_type":"m.replace","event_id":"$1"}}"#),
                  ts: sentAt + Int64(index), seq: Int64(index + 1), status: .sent)
        }
        let edited = message(more: edits)
        XCTAssertEqual(edited.editCount, 10)
        let counted = available(edited, signal, network: "signal")
        XCTAssertEqual(reason(.edit, in: counted), "Signal only lets you edit a message 10 times")
        XCTAssertTrue(counted.actions.contains(.showHistory), "an edited message has a history")
    }

    /// The engine's `edit_max_count` counts every m.replace, so silent edits (same words, a link preview added) use up
    /// the limit even though they do not make the message say "Edited" a second time.
    func testTheEditLimitCountsSilentEditsToo() {
        func edit(_ index: Int, body: String) -> Event {
            Event(eventID: "$e\(index)", roomID: "!room", sender: me, senderName: "me", mine: true,
                  type: "m.room.message",
                  content: json(#"{"msgtype":"m.text","body":"* \#(body)","m.new_content":{"msgtype":"m.text","body":"\#(body)"},"m.relates_to":{"rel_type":"m.replace","event_id":"$1"}}"#),
                  ts: sentAt + Int64(index), seq: Int64(index + 1), status: .sent)
        }
        // Two edits that change the words, then eight silent ones with the same words: ten in all.
        let edits = [edit(1, body: "v1"), edit(2, body: "v2")] + (3 ... 10).map { edit($0, body: "v2") }
        let edited = message(more: edits)
        XCTAssertEqual(edited.changedEditCount, 2, "only two changed what it says")
        XCTAssertEqual(edited.editCount, 10, "but the network counted ten")
        XCTAssertTrue(edited.isEdited)
        let atLimit = available(edited, signal, network: "signal")
        XCTAssertFalse(atLimit.actions.contains(.edit), "Edit is not offered at the limit")
        XCTAssertEqual(reason(.edit, in: atLimit), "Signal only lets you edit a message 10 times",
                       "Edit is greyed with the edit-count reason")

        // One short of the limit, still offered.
        let nine = message(more: Array(edits.prefix(9)))
        XCTAssertTrue(available(nine, signal, network: "signal").actions.contains(.edit))
    }

    func testGoogleMessagesOffersDeleteFromPhoneNotUnsend() {
        let result = available(message(), googleMessagesRCS, network: "gmessages")
        XCTAssertTrue(result.actions.contains(.deleteForMe))
        XCTAssertFalse(result.actions.contains(.unsend))
        XCTAssertEqual(reason(.unsend, in: result), "Google Messages can’t unsend")
        XCTAssertEqual(reason(.edit, in: result), "Google Messages can’t edit messages")
        XCTAssertEqual(MessageActions.deleteForMeTitle(in: googleMessagesRCS), "Delete from This Mac and Your Phone…")
        XCTAssertEqual(MessageActions.deleteForMeTitle(in: whatsApp), "Delete for Me…")
    }

    func testSlackReplyIsReplyInThread() {
        let result = available(message(mine: false), slack, network: "slack")
        XCTAssertTrue(result.actions.contains(.replyInThread))
        XCTAssertFalse(result.actions.contains(.reply))
        XCTAssertNil(reason(.reply, in: result))
    }

    func testSMSHasNoReply() {
        let result = available(message(mine: false), googleMessagesSMS, network: "gmessages")
        for action in [MessageAction.reply, .replyInThread] {
            XCTAssertFalse(result.actions.contains(action), "\(action)")
            XCTAssertNil(reason(action, in: result), "an SMS chat has no replies to grey: \(action)")
        }
        XCTAssertTrue(result.actions.contains(.react))
    }

    func testOthersMessagesCantBeEditedOrUnsent() {
        let result = available(message(mine: false), whatsApp, network: "whatsapp")
        for action in [MessageAction.edit, .unsend] {
            XCTAssertFalse(result.actions.contains(action), "\(action)")
            XCTAssertNil(reason(action, in: result), "not greyed either: it was never mine to change")
        }
        XCTAssertTrue(result.actions.contains(.insertAsDraft), "Insert as Draft is for others' messages")
        XCTAssertTrue(result.actions.contains(.deleteForMe), "anyone's message can leave this Mac")
        XCTAssertFalse(available(message(), whatsApp, network: "whatsapp").actions.contains(.insertAsDraft))
    }

    func testNoFeaturesOffersOnlyTheBasics() {
        let result = available(message(), .noFeatures, network: "telegram")
        XCTAssertEqual(result.actions, [.reply, .react, .bookmark, .markUnread, .deleteForMe, .copy, .copyWithTimestamp,
                                        .forward],
                       "in the message menu's order")
        XCTAssertEqual(result.unavailable, [
            Unavailable(action: .edit, reason: "Not available until Telegram connects"),
            Unavailable(action: .unsend, reason: "Not available until Telegram connects"),
        ])
    }

    func testTheMenuOrderAndEveryAction() {
        let link = #","format":"org.matrix.custom.html","formatted_body":"see <a href=\"https://x.test\">this</a>""#
        let others = message(mine: false, body: "see this (https://x.test)", extra: link, bookmarked: true)
        XCTAssertEqual(available(others, whatsApp, network: "whatsapp").actions,
                       [.reply, .react, .removeBookmark, .markUnread, .deleteForMe, .copy, .copyWithTimestamp,
                        .insertAsDraft, .openFirstLink, .forward])
        // In a group, on a network that runs: Reply Privately after Reply; Mark as Unread after Bookmark.
        XCTAssertEqual(available(others, whatsApp, network: "whatsapp", isDirect: false, networkRunning: true).actions,
                       [.reply, .replyPrivately, .react, .removeBookmark, .markUnread, .deleteForMe, .copy,
                        .copyWithTimestamp, .insertAsDraft, .openFirstLink, .forward])
        let slackGroup = available(others, slack, network: "slack", isDirect: false, networkRunning: true)
        XCTAssertEqual(Array(slackGroup.actions.prefix(2)), [.replyInThread, .replyPrivately])
        XCTAssertEqual(MessageActions.firstLink(in: others.rich), URL(string: "https://x.test"))
        // A bare address in plain text is a link too.
        XCTAssertEqual(MessageActions.firstLink(in: RichText(text: "go to https://y.test/a_b now", entities: [])),
                       URL(string: "https://y.test/a_b"))
        XCTAssertNil(MessageActions.firstLink(in: RichText(text: "no link here", entities: [])))
        XCTAssertEqual(available(message(), whatsApp, network: "whatsapp").actions,
                       [.edit, .reply, .react, .bookmark, .markUnread, .unsend, .deleteForMe, .copy, .copyWithTimestamp,
                        .forward])
        let inGroup = available(message(), whatsApp, network: "whatsapp", isDirect: false, networkRunning: true)
        XCTAssertEqual(inGroup.actions,
                       [.edit, .reply, .react, .bookmark, .markUnread, .unsend, .deleteForMe, .copy, .copyWithTimestamp,
                        .forward], "never Reply Privately to myself")
    }

    /// Reply Privately is someone else's message in a group, while the chat's network runs; anywhere else it is
    /// absent, never greyed.
    func testReplyPrivatelyOnlyInGroupsOnOthersMessages() {
        let others = message(mine: false)
        func offers(_ message: TimelineMessage, isDirect: Bool, running: Bool) -> Bool {
            let result = available(message, whatsApp, network: "whatsapp", isDirect: isDirect, networkRunning: running)
            XCTAssertNil(reason(.replyPrivately, in: result), "never greyed")
            return result.actions.contains(.replyPrivately)
        }
        XCTAssertTrue(offers(others, isDirect: false, running: true))
        XCTAssertFalse(offers(others, isDirect: true, running: true), "a one-to-one chat is private already")
        XCTAssertFalse(offers(others, isDirect: false, running: false), "the network isn't running")
        XCTAssertFalse(offers(message(mine: true), isDirect: false, running: true), "my own message")
        // Not on a note, a deleted message or one that couldn't be decrypted.
        let note = message(mine: false, msgtype: "m.notice",
                           extra: #","com.beeper.action_message":{"type":"call"},"fi.courier.call":{"state":"ended","media":"voice"}"#)
        XCTAssertTrue(note.isNote)
        XCTAssertFalse(offers(note, isDirect: false, running: true))
        let deleted = message(mine: false, more: [
            Event(eventID: "$d", roomID: "!room", sender: "@ann:example.test", senderName: "Ann", mine: false,
                  type: "m.room.redaction", content: json(#"{"redacts":"$1"}"#), ts: sentAt + 1, seq: 2, status: .sent),
        ])
        XCTAssertFalse(offers(deleted, isDirect: false, running: true))
        // The menu's line.
        XCTAssertEqual(MessageMenu.title(of: .replyPrivately, features: whatsApp), "Reply Privately…")
    }

    /// Ruling 19: Mark as Unread is on any message with a place in the chat everyone sees: others' (their deleted and
    /// undecryptable ones too) and mine that went (my deleted one too). Never on a note, or one of mine that hasn't
    /// gone (held, waiting, sending, failed). Never greyed.
    func testMarkUnreadOnAnyMessageButNotesAndQueued() {
        func offers(_ message: TimelineMessage) -> Bool {
            let result = available(message, whatsApp, network: "whatsapp")
            XCTAssertNil(reason(.markUnread, in: result), "never greyed")
            return result.actions.contains(.markUnread)
        }
        XCTAssertTrue(offers(message(mine: false)))
        XCTAssertTrue(offers(message(mine: true)))
        XCTAssertFalse(offers(message(status: .failed)), "it never went: no one else sees it")
        XCTAssertFalse(offers(message(status: .pending)))
        XCTAssertTrue(offers(message(mine: true, more: [
            Event(eventID: "$d", roomID: "!room", sender: me, senderName: "me", mine: true,
                  type: "m.room.redaction", content: json(#"{"redacts":"$1"}"#), ts: sentAt + 1, seq: 2, status: .sent),
        ])), "my deleted message's place")
        XCTAssertTrue(offers(message(mine: false, more: [
            Event(eventID: "$d", roomID: "!room", sender: "@ann:example.test", senderName: "Ann", mine: false,
                  type: "m.room.redaction", content: json(#"{"redacts":"$1"}"#), ts: sentAt + 1, seq: 2, status: .sent),
        ])), "a deleted message's place")
        XCTAssertFalse(offers(message(status: .queued)), "a held message offers nothing")
        XCTAssertFalse(offers(message(status: .waiting)), "a waiting message offers nothing: Don't Send is on its line")
        let note = message(mine: false, msgtype: "m.notice",
                           extra: #","com.beeper.action_message":{"type":"call"},"fi.courier.call":{"state":"ended","media":"voice"}"#)
        XCTAssertFalse(offers(note), "the engine refuses a note (Ruling P2)")
        XCTAssertEqual(MessageMenu.title(of: .markUnread, features: whatsApp), "Mark as Unread")
    }

    func testHeldFailedAndDeletedMessagesOfferLittle() {
        let held = available(message(status: .queued), whatsApp, network: "whatsapp")
        XCTAssertEqual(held.actions, [], "a held message offers nothing: clicking it undoes")
        XCTAssertEqual(held.unavailable, [])

        let failed = available(message(status: .failed), whatsApp, network: "whatsapp")
        XCTAssertEqual(failed.actions, [.copy, .copyWithTimestamp], "Retry and Delete are on its status line")

        let deleted = message(more: [
            Event(eventID: "$d", roomID: "!room", sender: me, senderName: "me", mine: true, type: "m.room.redaction",
                  content: json(#"{"redacts":"$1"}"#), ts: sentAt + 1, seq: 2, status: .sent),
        ])
        XCTAssertEqual(available(deleted, whatsApp, network: "whatsapp").actions, [.markUnread, .deleteForMe])
        XCTAssertEqual(available(message(status: .waiting), whatsApp, network: "whatsapp").actions,
                       [.copy, .copyWithTimestamp], "B13: a waiting message offers Copy; Don't Send is on its line")
        XCTAssertEqual(available(message(status: .waiting, reason: StatusLine.noAccountReason), whatsApp,
                                 network: "whatsapp").actions, [.copy, .copyWithTimestamp], "and one with no account")

        // A photo of mine can't be edited, so Edit isn't offered at all; it can still be forwarded.
        let photo = available(message(body: "beach.jpg", msgtype: "m.image"), whatsApp, network: "whatsapp")
        XCTAssertFalse(photo.actions.contains(.edit))
        XCTAssertNil(reason(.edit, in: photo))
        XCTAssertFalse(photo.actions.contains(.copy), "nothing to copy: it has no caption")
        XCTAssertTrue(photo.actions.contains(.forward))
    }

    /// Ruling 30: the action takes the network's id, as the engine names it, and the greyed line its name. A raw id
    /// never reaches a person.
    func testGreyedLinesNameTheNetworkNeverItsID() throws {
        XCTAssertEqual(NetworkNames.displayName(of: "whatsapp"), "WhatsApp")
        XCTAssertEqual(NetworkNames.displayName(of: "signal"), "Signal")
        XCTAssertEqual(NetworkNames.displayName(of: "telegram"), "Telegram")
        XCTAssertEqual(NetworkNames.displayName(of: "gmessages"), "Google Messages")
        XCTAssertEqual(NetworkNames.displayName(of: "slack"), "Slack")
        XCTAssertEqual(NetworkNames.displayName(of: "gchat"), "Google Chat")
        XCTAssertEqual(NetworkNames.displayName(of: "discord"), "Discord")
        XCTAssertEqual(NetworkNames.displayName(of: "facebook"), "Facebook Messenger")
        XCTAssertEqual(NetworkNames.displayName(of: "instagram"), "Instagram")
        XCTAssertEqual(NetworkNames.displayName(of: "twitter"), "X")
        XCTAssertEqual(NetworkNames.displayName(of: "linkedin"), "LinkedIn")
        XCTAssertEqual(NetworkNames.displayName(of: "gvoice"), "Google Voice")
        XCTAssertEqual(NetworkNames.displayName(of: "bluesky"), "Bluesky")
        XCTAssertEqual(NetworkNames.displayName(of: "imessage"), "iMessage")
        XCTAssertNil(NetworkNames.displayName(of: "matrix"))
        // The protocol's list of every network, which the engine's registry is checked against too: all five,
        // Slack and Google Messages included, not only the ones the accounts example shows.
        let dir = try XCTUnwrap(ProtocolConformanceTests.protocolDirectory())
        let list = try JSONSerialization.jsonObject(with: Data(
            contentsOf: dir.appendingPathComponent("networks.json"))) as? [String: Any]
        let networks = try XCTUnwrap(list?["networks"] as? [[String: Any]])
        var listed: [String: String] = [:]
        for network in networks {
            listed[try XCTUnwrap(network["name"] as? String)] = try XCTUnwrap(network["display_name"] as? String)
        }
        XCTAssertEqual(NetworkNames.names, listed)
        // The protocol's own accounts example agrees.
        let example = try JSONSerialization.jsonObject(with: Data(
            contentsOf: dir.appendingPathComponent("examples/accounts.list.json"))) as? [String: Any]
        let accounts = try XCTUnwrap(((example?["response"] as? [String: Any])?["result"] as? [String: Any])?["accounts"]
            as? [[String: Any]])
        XCTAssertFalse(accounts.isEmpty)
        for account in accounts {
            let id = try XCTUnwrap(account["network"] as? String)
            XCTAssertEqual(NetworkNames.displayName(of: id), account["display_name"] as? String, id)
        }

        // A network this app doesn't know is "this network", never "matrix".
        let unknown = available(message(), googleMessagesRCS, network: "matrix")
        XCTAssertEqual(reason(.unsend, in: unknown), "This network can’t unsend")
        let nothing = available(message(), .noFeatures, network: "matrix")
        XCTAssertEqual(reason(.edit, in: nothing), "Not available until this network connects")
        XCTAssertEqual(ChatFeatures(source: .stored).pollsUnavailableReason(network: "matrix"),
                       "Polls aren’t available on this network")
        for line in unknown.unavailable + nothing.unavailable { XCTAssertFalse(line.reason.contains("matrix")) }
    }

    func testWhatAChatKeeps() {
        XCTAssertTrue(whatsApp.keeps(.bold))
        XCTAssertFalse(whatsApp.keeps(.spoiler))
        XCTAssertFalse(ChatFeatures.noFeatures.keeps(.bold))
        // max_text_length counts bytes of UTF-8, not characters: 🎉 is four.
        let short = ChatFeatures(maxTextLength: 8, source: .stored)
        XCTAssertTrue(short.fits(text: "12345678"))
        XCTAssertFalse(short.fits(text: "123456789"))
        XCTAssertTrue(short.fits(text: "🎉🎉"))
        XCTAssertFalse(short.fits(text: "🎉🎉1"))
        XCTAssertTrue(ChatFeatures(maxTextLength: 0, source: .stored).fits(text: String(repeating: "a", count: 100_000)),
                      "0 is no limit")
        XCTAssertNil(whatsApp.pollsUnavailableReason(network: "whatsapp"))
        XCTAssertEqual(ChatFeatures(source: .stored).pollsUnavailableReason(network: "telegram"),
                       "Polls aren’t available on Telegram")
    }

    func testGroupCapabilityFlagsRoundTrip() throws {
        let features = ChatFeatures(
            source: .network,
            canSetName: true,
            canSetTopic: true,
            canSetAvatar: false,
            canInvite: true,
            canKick: true,
            canSetAdmin: true,
            canLeave: true,
            canDelete: false,
            deleteLeavesGroup: true
        )
        let encoded = try JSONEncoder().encode(features)
        let decoded = try JSONDecoder().decode(ChatFeatures.self, from: encoded)
        XCTAssertEqual(decoded, features)
        XCTAssertTrue(decoded.canSetName)
        XCTAssertTrue(decoded.canSetTopic)
        XCTAssertFalse(decoded.canSetAvatar)
        XCTAssertTrue(decoded.canInvite)
        XCTAssertTrue(decoded.canKick)
        XCTAssertTrue(decoded.canSetAdmin)
        XCTAssertTrue(decoded.canLeave)
        XCTAssertFalse(decoded.canDelete)
        XCTAssertTrue(decoded.deleteLeavesGroup)
    }

    func testNetworkRefusedErrorWording() {
        let err = EngineError.rpc(.networkRefused, message: "network refused", reason: nil)
        XCTAssertEqual(EngineErrorText.text(for: err, network: "whatsapp", fallback: "fallback"),
                       "WhatsApp didn’t accept that change.")
        XCTAssertEqual(EngineErrorText.text(for: err, network: "signal", fallback: "fallback"),
                       "Signal didn’t accept that change.")
        XCTAssertEqual(EngineErrorText.text(for: err, network: "matrix", fallback: "fallback"),
                       "The network didn’t accept that change.")
        XCTAssertEqual(EngineErrorText.text(for: err, fallback: "fallback"),
                       "The network didn’t accept that change.")
    }

    func testMediaCapabilityAndProtocolV7TypesRoundTrip() throws {
        XCTAssertGreaterThanOrEqual(CourierProtocol.version, 7, "these v7 media types need protocol 7 or later")

        let voiceCap = FileKindFeatures(
            supported: true,
            mimeTypes: ["audio/ogg; codecs=opus"],
            caption: false,
            maxCaptionLength: 0,
            maxSize: 100 * 1024 * 1024,
            maxDurationSec: 3600
        )
        let imageCap = FileKindFeatures(
            supported: true,
            mimeTypes: ["image/jpeg", "image/png"],
            caption: true,
            maxCaptionLength: 1024,
            maxSize: 10 * 1024 * 1024,
            maxDurationSec: 0
        )
        let features = ChatFeatures(
            source: .stored,
            imageFeatures: imageCap,
            voiceFeatures: voiceCap,
            locationSupported: true,
            linkPreviewsSupported: true
        )
        let encodedFeatures = try JSONEncoder().encode(features)
        let decodedFeatures = try JSONDecoder().decode(ChatFeatures.self, from: encodedFeatures)
        XCTAssertEqual(decodedFeatures, features)
        XCTAssertTrue(decodedFeatures.supportsVoiceSend)
        XCTAssertTrue(decodedFeatures.supportsLocationSend)
        XCTAssertFalse(decodedFeatures.supportsStickers)
        XCTAssertEqual(decodedFeatures.maxSizeBytes(for: "m.image"), 10 * 1024 * 1024)
        XCTAssertEqual(decodedFeatures.maxSizeBytes(for: "m.voice"), 100 * 1024 * 1024)
        XCTAssertNil(decodedFeatures.maxSizeBytes(for: "m.video"))
        XCTAssertTrue(decodedFeatures.supportsCaption(for: "m.image"))
        XCTAssertFalse(decodedFeatures.supportsCaption(for: "m.voice"))

        let preview = LinkPreviewItem(
            matchedURL: "https://example.test/article",
            url: "https://example.test/article",
            title: "Example Article",
            siteName: "Example",
            description: "Synthetic summary",
            imagePath: "/tmp/preview.jpg",
            imageWidth: 600,
            imageHeight: 315,
            blurhash: "LEHV6nWB2yk8pyo0adR*.7kCMdnj"
        )
        let ev = Event(
            eventID: "$media1",
            roomID: "!r1:courier.local",
            sender: "@alice:courier.local",
            senderName: "Alice Example",
            mine: false,
            type: "m.room.message",
            content: json(#"{"msgtype":"m.audio","body":"voice.ogg"}"#),
            ts: sentAt,
            seq: 1,
            status: .sent,
            thumbnailPath: "/tmp/thumb.jpg",
            blurhash: "LEHV6nWB2yk8pyo0adR*.7kCMdnj",
            durationMS: 4200,
            waveform: [10, 40, 80, 20],
            isGIF: false,
            isAnimated: false,
            viewOnce: true,
            geoURI: "geo:37.7749,-122.4194",
            linkPreviews: [preview],
            played: true
        )
        let encodedEvent = try JSONEncoder().encode(ev)
        let decodedEvent = try JSONDecoder().decode(Event.self, from: encodedEvent)
        XCTAssertEqual(decodedEvent, ev)
        XCTAssertEqual(decodedEvent.thumbnailPath, "/tmp/thumb.jpg")
        XCTAssertEqual(decodedEvent.blurhash, "LEHV6nWB2yk8pyo0adR*.7kCMdnj")
        XCTAssertEqual(decodedEvent.durationMS, 4200)
        XCTAssertEqual(decodedEvent.waveform, [10, 40, 80, 20])
        XCTAssertEqual(decodedEvent.viewOnce, true)
        XCTAssertEqual(decodedEvent.geoURI, "geo:37.7749,-122.4194")
        XCTAssertEqual(decodedEvent.linkPreviews, [preview])
        XCTAssertEqual(decodedEvent.played, true)

        let markPlayed = MarkPlayedParams(roomID: "!r1:courier.local", eventID: "$media1")
        XCTAssertEqual(try JSONDecoder().decode(MarkPlayedParams.self, from: JSONEncoder().encode(markPlayed)), markPlayed)

        let sendVoice = SendVoiceParams(roomID: "!r1:courier.local", path: "/tmp/voice.ogg", durationMS: 4200, waveform: [10, 40, 80], replyTo: "$1")
        XCTAssertEqual(try JSONDecoder().decode(SendVoiceParams.self, from: JSONEncoder().encode(sendVoice)), sendVoice)

        let sendLoc = SendLocationParams(roomID: "!r1:courier.local", latitude: 37.7749, longitude: -122.4194, label: "Civic Center", replyTo: nil)
        XCTAssertEqual(try JSONDecoder().decode(SendLocationParams.self, from: JSONEncoder().encode(sendLoc)), sendLoc)

        let sendParams = SendParams(roomID: "!r1:courier.local", body: "https://example.test", disableLinkPreview: true)
        XCTAssertEqual(try JSONDecoder().decode(SendParams.self, from: JSONEncoder().encode(sendParams)).disableLinkPreview, true)
    }

    func testStickerAndGIFFeaturesDecodeAndConservativeDefaults() throws {
        XCTAssertFalse(ChatFeatures.noFeatures.sticker.supported)
        XCTAssertEqual(ChatFeatures.noFeatures.sticker.mimeTypes, [])
        XCTAssertFalse(ChatFeatures.noFeatures.gif.supported)
        XCTAssertEqual(ChatFeatures.noFeatures.gif.mimeTypes, [])
        XCTAssertFalse(ChatFeatures.conservative.sticker.supported)
        XCTAssertFalse(ChatFeatures.conservative.gif.supported)

        let stickerCap = MediaCapFeatureWire(
            supported: true,
            mimeTypes: ["image/png", "image/webp"],
            captions: false,
            maxCaptionLength: nil,
            maxSize: 16 * 1024 * 1024
        )
        let gifCap = MediaCapFeatureWire(
            supported: true,
            mimeTypes: ["video/mp4"],
            captions: true,
            maxCaptionLength: 1024,
            maxSize: 16 * 1024 * 1024
        )
        let stickerKind = FileKindFeatures(
            supported: true,
            mimeTypes: ["image/png", "image/webp"],
            caption: false,
            maxCaptionLength: nil,
            maxSize: 16 * 1024 * 1024
        )
        let gifKind = FileKindFeatures(
            supported: true,
            mimeTypes: ["video/mp4"],
            caption: true,
            maxCaptionLength: 1024,
            maxSize: 16 * 1024 * 1024
        )
        let features = ChatFeatures(
            source: .stored,
            gifFeatures: gifKind,
            stickerFeatures: stickerKind
        )
        let encoded = try JSONEncoder().encode(features)
        let decoded = try JSONDecoder().decode(ChatFeatures.self, from: encoded)
        XCTAssertEqual(decoded.sticker, stickerCap)
        XCTAssertEqual(decoded.gif, gifCap)
        XCTAssertTrue(decoded.supportsStickers)
        XCTAssertTrue(decoded.supportsGIFs)
        XCTAssertEqual(decoded.maxSizeBytes(for: "m.sticker"), 16 * 1024 * 1024)
        XCTAssertEqual(decoded.maxSizeBytes(for: "fi.mau.gif"), 16 * 1024 * 1024)
        XCTAssertFalse(decoded.supportsCaption(for: "m.sticker"))
        XCTAssertTrue(decoded.supportsCaption(for: "fi.mau.gif"))

        // Round-trip Go's actual JSON output where max_caption_length and max_size are omitted (omitempty).
        let goOmittedJSON = Data(#"{"supported":true,"mime_types":["image/webp"],"captions":false}"#.utf8)
        let decodedOmitted = try JSONDecoder().decode(MediaCapFeatureWire.self, from: goOmittedJSON)
        XCTAssertNil(decodedOmitted.maxCaptionLength)
        XCTAssertNil(decodedOmitted.maxSize)
        let reencoded = try JSONSerialization.jsonObject(with: JSONEncoder().encode(decodedOmitted)) as? [String: Any]
        XCTAssertNil(reencoded?["max_caption_length"])
        XCTAssertNil(reencoded?["max_size"])

        // Disagreement between sticker/gif and sticker_features/gif_features on the wire derives from the file-kind fields instead of failing decoding.
        var badObj = try JSONSerialization.jsonObject(with: encoded) as? [String: Any] ?? [:]
        badObj["sticker"] = ["supported": false, "mime_types": [] as [String], "captions": false] as [String: Any]
        badObj["gif"] = ["supported": false, "mime_types": [] as [String], "captions": false] as [String: Any]
        let badData = try JSONSerialization.data(withJSONObject: badObj)
        let recovered = try JSONDecoder().decode(ChatFeatures.self, from: badData)
        XCTAssertEqual(recovered.sticker, stickerCap, "sticker must be derived from sticker_features when sticker disagrees")
        XCTAssertEqual(recovered.gif, gifCap, "gif must be derived from gif_features when gif disagrees")
        XCTAssertTrue(recovered.supportsStickers)
        XCTAssertTrue(recovered.supportsGIFs)
    }

    func testGoogleChatRoomFeaturesToggleThreadAndMentionRoomByRoomType() throws {
        // 1. Capabilities come from the engine's room.features, never from the network name: no app source that
        //    touches ChatFeatures may branch on "gchat", and no source may build features with a local forRoom factory.
        let protoDir = try XCTUnwrap(ProtocolConformanceTests.protocolDirectory())
        let sourcesDir = protoDir.deletingLastPathComponent().appendingPathComponent("app/Sources")
        let enumerator = try XCTUnwrap(FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil))
        var scanned = 0
        for case let file as URL in enumerator where file.pathExtension == "swift" {
            let source = try String(contentsOf: file, encoding: .utf8)
            scanned += 1
            XCTAssertFalse(source.contains("func forRoom("),
                           "\(file.lastPathComponent): ChatFeatures must come from the engine's room.features wire shape, not a local forRoom factory")
            guard source.contains("ChatFeatures") else { continue }
            for gate in ["case \"gchat\"", "== \"gchat\"", "\"gchat\" =="] {
                XCTAssertFalse(source.contains(gate), "\(file.lastPathComponent) must not gate capabilities by network name (\(gate))")
            }
        }
        XCTAssertGreaterThan(scanned, 10, "the app sources must be readable from the test's data")

        // 2. Verify decoding from the Go engine's real actions.Features wire shape for threaded Space, unthreaded Space, and DM.
        func makeWireJSON(thread: Bool, mentionRoom: Bool) -> Data {
            Data("""
            {
              "reply": true,
              "thread": \(thread),
              "reply_is_thread": false,
              "edit": true,
              "edit_max_age_ms": 0,
              "edit_max_count": 0,
              "unsend": true,
              "unsend_max_age_ms": 0,
              "delete_reaches_phone": false,
              "hide_deleted_placeholder": false,
              "poll": null,
              "disappearing": null,
              "current_timer": null,
              "formatting": ["bold", "italic", "strikethrough", "code", "pre", "blockquote", "bullet_list", "ordered_list", "link", "mention"],
              "mention_room": \(mentionRoom),
              "max_text_length": 4096,
              "source": "network",
              "can_set_name": false,
              "can_set_topic": false,
              "can_set_avatar": false,
              "can_invite": false,
              "can_kick": false,
              "can_set_admin": false,
              "can_leave": false,
              "can_delete": false,
              "delete_leaves_group": false,
              "image_features": {"supported": true, "mime_types": ["image/*"], "caption": true, "max_caption_length": 4096, "max_size": 209715200},
              "video_features": {"supported": true, "mime_types": ["video/*"], "caption": true, "max_caption_length": 4096, "max_size": 209715200},
              "audio_features": {"supported": true, "mime_types": ["audio/*"], "caption": true, "max_caption_length": 4096, "max_size": 209715200},
              "voice_features": {"supported": true, "mime_types": ["audio/*"], "caption": true, "max_caption_length": 4096, "max_size": 209715200},
              "file_features": {"supported": true, "mime_types": ["*/*"], "caption": true, "max_caption_length": 4096, "max_size": 209715200},
              "gif_features": {"supported": true, "mime_types": ["image/gif"], "caption": true, "max_caption_length": 4096, "max_size": 209715200},
              "sticker_features": null,
              "sticker": {"supported": false, "mime_types": [], "captions": false},
              "gif": {"supported": true, "mime_types": ["image/gif"], "captions": true, "max_caption_length": 4096, "max_size": 209715200},
              "location_supported": false,
              "link_previews_supported": true
            }
            """.utf8)
        }

        let threadedSpace = try JSONDecoder().decode(ChatFeatures.self, from: makeWireJSON(thread: true, mentionRoom: true))
        XCTAssertTrue(threadedSpace.thread)
        XCTAssertTrue(threadedSpace.reply)
        XCTAssertFalse(threadedSpace.replyIsThread)
        XCTAssertTrue(threadedSpace.mentionRoom)
        XCTAssertTrue(threadedSpace.edit)
        XCTAssertTrue(threadedSpace.unsend)
        XCTAssertEqual(threadedSpace.maxTextLength, 4096)
        XCTAssertEqual(threadedSpace.maxSizeBytes(for: "m.file"), 200 * 1024 * 1024)
        XCTAssertEqual(threadedSpace.maxSizeBytes(for: "m.image"), 200 * 1024 * 1024)
        XCTAssertEqual(threadedSpace.maxSizeBytes(for: "m.video"), 200 * 1024 * 1024)
        XCTAssertEqual(threadedSpace.maxSizeBytes(for: "m.audio"), 200 * 1024 * 1024)
        XCTAssertTrue(threadedSpace.supportsGIFs)
        XCTAssertFalse(threadedSpace.supportsStickers)
        XCTAssertFalse(threadedSpace.supportsLocationSend)

        let unthreadedSpace = try JSONDecoder().decode(ChatFeatures.self, from: makeWireJSON(thread: false, mentionRoom: true))
        XCTAssertFalse(unthreadedSpace.thread)
        XCTAssertTrue(unthreadedSpace.reply)
        XCTAssertTrue(unthreadedSpace.mentionRoom)
        XCTAssertEqual(unthreadedSpace.maxTextLength, 4096)

        let dm = try JSONDecoder().decode(ChatFeatures.self, from: makeWireJSON(thread: false, mentionRoom: false))
        XCTAssertFalse(dm.thread)
        XCTAssertTrue(dm.reply)
        XCTAssertFalse(dm.mentionRoom)
        XCTAssertEqual(dm.maxTextLength, 4096)

        let msg = message(mine: true)
        let threadedActions = available(msg, threadedSpace, network: "gchat", isDirect: false, networkRunning: true)
        XCTAssertTrue(threadedActions.actions.contains(.reply))
        XCTAssertTrue(threadedActions.actions.contains(.replyInThread))
        XCTAssertTrue(threadedActions.actions.contains(.edit))
        XCTAssertTrue(threadedActions.actions.contains(.unsend))

        let dmActions = available(msg, dm, network: "gchat", isDirect: true, networkRunning: true)
        XCTAssertTrue(dmActions.actions.contains(.reply))
        XCTAssertFalse(dmActions.actions.contains(.replyInThread))
    }
}
