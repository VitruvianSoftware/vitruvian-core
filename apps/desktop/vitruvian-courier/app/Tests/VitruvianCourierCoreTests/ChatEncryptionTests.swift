// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

final class ChatEncryptionTests: XCTestCase {
    /// Every network the app knows, with what Chat Info says about it for a room the bridge on this Mac marks as
    /// encrypted (`RoomInfoResult.encrypted`) and for one it doesn't. The flag is only that hop: a WhatsApp chat is
    /// end-to-end encrypted on WhatsApp's side whatever it says.
    func testEncryptionPerNetwork() {
        enum Answer { case e2e, notE2E, notConfirmed }
        let table: [(network: String, name: String, roomFlag: Answer, noFlag: Answer)] = [
            ("whatsapp", "WhatsApp", .e2e, .e2e),
            ("signal", "Signal", .e2e, .e2e),
            ("imessage", "iMessage", .e2e, .e2e),
            ("gmessages", "Google Messages", .e2e, .notConfirmed),
            ("facebook", "Facebook Messenger", .e2e, .notConfirmed),
            ("instagram", "Instagram", .e2e, .notConfirmed),
            ("telegram", "Telegram", .notE2E, .notE2E),
            ("slack", "Slack", .notE2E, .notE2E),
            ("gchat", "Google Chat", .notE2E, .notE2E),
            ("discord", "Discord", .notE2E, .notE2E),
            ("twitter", "X", .notE2E, .notE2E),
            ("linkedin", "LinkedIn", .notE2E, .notE2E),
            ("gvoice", "Google Voice", .notE2E, .notE2E),
            ("bluesky", "Bluesky", .notE2E, .notE2E),
        ]
        func check(_ got: ChatEncryption, _ want: Answer, _ name: String, _ message: String) {
            switch want {
            case .e2e: XCTAssertEqual(got, .endToEnd(networkName: name), message)
            case .notE2E: XCTAssertEqual(got, .notEndToEnd(networkName: name), message)
            case .notConfirmed: XCTAssertEqual(got, .notConfirmed(networkName: name), message)
            }
        }
        for row in table {
            check(ChatEncryption.of(network: row.network, roomEncrypted: true), row.roomFlag, row.name, "\(row.network), room encrypted")
            check(ChatEncryption.of(network: row.network, roomEncrypted: false), row.noFlag, row.name, "\(row.network), room not encrypted")
        }
        // Every network the app names is in the table: none is left to a guess.
        XCTAssertEqual(Set(table.map(\.network)), Set(NetworkNames.names.keys))
    }

    /// Chat Info asks with the room it has: `of(info)` takes the room's network and its encrypted flag, so a WhatsApp
    /// room with no flag is still end-to-end, and a Google Messages room is end-to-end only when flagged. The padlock
    /// is closed for an end-to-end chat and open otherwise, and a network that never encrypts adds no note.
    func testChatInfoUsesTheRoomsNetworkAndFlagAndThePadlockFollowsTheAnswer() {
        func info(_ network: String, encrypted: Bool) -> RoomInfoResult {
            RoomInfoResult(roomID: "!r:x", name: "Alice", remoteName: "Alice", network: network, isDirect: true,
                           encrypted: encrypted,
                           features: ChatFeatures(reply: true, edit: false, unsend: false, deleteReachesPhone: true,
                                                  source: .stored))
        }
        let whatsApp = ChatEncryption.of(info("whatsapp", encrypted: false))
        XCTAssertEqual(whatsApp, .endToEnd(networkName: "WhatsApp"))
        XCTAssertEqual(whatsApp.symbolName, "lock.fill")
        XCTAssertNotNil(whatsApp.note, "says why the messages can be read here")
        XCTAssertEqual(ChatEncryption.of(info("gmessages", encrypted: true)), .endToEnd(networkName: "Google Messages"))
        XCTAssertEqual(ChatEncryption.of(info("gmessages", encrypted: false)),
                       .notConfirmed(networkName: "Google Messages"))
        let slack = ChatEncryption.of(info("slack", encrypted: true))
        XCTAssertEqual(slack, .notEndToEnd(networkName: "Slack"))
        XCTAssertEqual(slack.symbolName, "lock.open")
        XCTAssertNil(slack.note)
    }

    /// A network the app doesn't know is not called unencrypted, and is called encrypted only when its room says so.
    func testAnUnknownNetworkIsEncryptedOnlyWhenItsRoomSaysSoElseNotConfirmed() {
        let flagged = ChatEncryption.of(network: "newchat", roomEncrypted: true)
        XCTAssertEqual(flagged, .endToEnd(networkName: "this network"))
        XCTAssertEqual(flagged.title, "End-to-end encrypted on this network")
        let unflagged = ChatEncryption.of(network: "newchat", roomEncrypted: false)
        XCTAssertEqual(unflagged, .notConfirmed(networkName: "this network"))
        XCTAssertEqual(unflagged.title, "End-to-end encryption isn’t confirmed on this network")
        XCTAssertEqual(unflagged.symbolName, "lock.open")
    }

    func testTheNoteSaysWhichChatsAreEncryptedOnlyForGoogleMessages() {
        XCTAssertEqual(ChatEncryption.of(network: "gmessages", roomEncrypted: false).note,
                       "RCS chats are end-to-end encrypted and SMS texts aren’t, and this chat doesn’t say which it is.")
        XCTAssertEqual(ChatEncryption.of(network: "facebook", roomEncrypted: false).note,
                       "This chat doesn’t say whether it is end-to-end encrypted.")
    }
}
