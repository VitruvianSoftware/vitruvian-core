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

package dev.vitruvian.remote.comms

import android.content.Context
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.provider.ContactsContract
import android.provider.Telephony
import android.telecom.TelecomManager
import android.util.Base64
import dev.vitruvian.remote.bridge.PhoneTool
import dev.vitruvian.remote.bridge.PhoneTools
import dev.vitruvian.remote.bridge.ToolResult
import dev.vitruvian.remote.bridge.tool
import dev.vitruvian.remote.state.BridgePolicy
import dev.vitruvian.remote.state.CommsPolicy
import dev.vitruvian.remote.state.ContinuityPolicy
import dev.vitruvian.remote.state.ToolTier
import java.io.ByteArrayOutputStream
import org.json.JSONArray
import org.json.JSONObject

/**
 * Slice 2 Comms Phone Bridge tools: `phone.telephony.action`, `sms.threads`, `sms.thread`, and
 * `contacts.list`.
 */
public object CommsTools {
  private const val DEFAULT_THREADS = 30
  private const val MAX_THREADS = 100
  private const val DEFAULT_MESSAGES = 50
  private const val MAX_MESSAGES = 200
  private const val DEFAULT_CONTACTS = 50
  private const val MAX_CONTACTS = 200

  public fun all(context: Context): List<PhoneTool> =
      listOf(
          telephonyAction(context),
          smsThreads(context),
          smsThread(context),
          smsAttachment(context),
          contactsList(context),
      )

  // --- phone.telephony.action -------------------------------------------

  private fun telephonyAction(context: Context): PhoneTool =
      tool(
          name = "phone.telephony.action",
          tier = ToolTier.Outbound,
          description =
              "Silences the incoming call ringer (mute_ringer, act tier), declines a call " +
                  "(decline, outbound tier), or sends an SMS reply (reply_sms, outbound tier).",
          inputSchema =
              """
              {"type":"object","required":["action"],"properties":{
                "action":{"type":"string","enum":["mute_ringer","decline","reply_sms"]},
                "number":{"type":"string","description":"Phone number for reply_sms"},
                "text":{"type":"string","description":"SMS body for reply_sms"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val action = args.optString("action").trim().lowercase()
        when (action) {
          "mute_ringer" -> {
            PhoneTools.requirePermission(context, "read_phone_state")
                ?: runCatching {
                      val telecom = context.getSystemService(TelecomManager::class.java)
                      @Suppress("MissingPermission")
                      if (telecom != null) {
                        telecom.silenceRinger()
                      } else {
                        context
                            .getSystemService(AudioManager::class.java)
                            ?.adjustStreamVolume(
                                AudioManager.STREAM_RING, AudioManager.ADJUST_MUTE, 0)
                      }
                      ToolResult(
                          JSONObject().put("ok", true).put("action", "mute_ringer").toString())
                    }
                    .getOrElse {
                      ToolResult("could not silence ringer: ${it.message}", isError = true)
                    }
          }
          "decline" -> {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
              return@tool ToolResult(
                  "declining calls requires Android 9 (API 28) or newer.", isError = true)
            }
            PhoneTools.requirePermission(context, "answer_phone_calls")
                ?: runCatching {
                      val telecom =
                          context.getSystemService(TelecomManager::class.java)
                              ?: return@runCatching ToolResult(
                                  "TelecomManager unavailable on this phone.", isError = true)
                      @Suppress("DEPRECATION", "MissingPermission") val ended = telecom.endCall()
                      if (ended) {
                        ToolResult(JSONObject().put("ok", true).put("action", "decline").toString())
                      } else {
                        ToolResult("no active ringing call to decline.", isError = true)
                      }
                    }
                    .getOrElse {
                      ToolResult("could not decline call: ${it.message}", isError = true)
                    }
          }
          "reply_sms" -> {
            val number = args.optString("number").trim()
            val text = args.optString("text").ifBlank { args.optString("body") }
            if (number.isBlank() || text.isBlank()) {
              return@tool ToolResult(
                  "\"number\" and \"text\" are required for action=reply_sms.", isError = true)
            }
            if (text.length > CommsPolicy.MAX_SMS_TEXT_CHARS) {
              return@tool ToolResult("SMS text exceeds 4 KiB limit.", isError = true)
            }
            PhoneTools.requirePermission(context, "send_sms")
                ?: runCatching {
                      val parts = PhoneTools.sendMultipartSms(context, number, text)
                      // Best-effort silence ringer when replying to an incoming call.
                      runCatching {
                        @Suppress("MissingPermission")
                        context.getSystemService(TelecomManager::class.java)?.silenceRinger()
                      }
                      ToolResult(
                          JSONObject()
                              .put("ok", true)
                              .put("action", "reply_sms")
                              .put("to", number)
                              .put("parts", parts)
                              .toString())
                    }
                    .getOrElse {
                      ToolResult("could not send reply SMS: ${it.message}", isError = true)
                    }
          }
          else ->
              ToolResult(
                  "Unknown telephony action '$action'; expected mute_ringer, decline, or reply_sms.",
                  isError = true,
              )
        }
      }

  // --- sms.threads ------------------------------------------------------

  private data class ThreadAccum(
      val threadId: String,
      var address: String,
      val addresses: LinkedHashSet<String> = LinkedHashSet(),
      var snippet: String,
      var dateMs: Long,
      var unreadCount: Int,
  )

  private fun smsThreads(context: Context): PhoneTool =
      tool(
          name = "sms.threads",
          tier = ToolTier.Read,
          description =
              "Lists the newest SMS/MMS conversation threads with thread_id, snippet, address, " +
                  "optional addresses (group threads), contact_name, date, and unread_count.",
          inputSchema =
              """
              {"type":"object","properties":{
                "limit":{"type":"integer","description":"Max threads to return (default 30, max 100)"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        PhoneTools.requirePermission(context, "read_sms")
            ?: run {
              val limit = args.optInt("limit", DEFAULT_THREADS).coerceIn(1, MAX_THREADS)
              val threads = LinkedHashMap<String, ThreadAccum>()
              PhoneTools.query(
                  context,
                  Telephony.Sms.CONTENT_URI,
                  arrayOf(
                      Telephony.Sms.THREAD_ID,
                      Telephony.Sms.ADDRESS,
                      Telephony.Sms.BODY,
                      Telephony.Sms.DATE,
                      Telephony.Sms.READ,
                  ),
                  null,
                  null,
                  "${Telephony.Sms.DATE} DESC",
              ) { cursor ->
                var scanned = 0
                while (cursor.moveToNext() && scanned < 1000) {
                  scanned++
                  val threadId = cursor.getLong(0).toString()
                  if (threadId == "0") continue
                  val address = cursor.getString(1).orEmpty().trim()
                  val body = cursor.getString(2).orEmpty()
                  val dateMs = cursor.getLong(3)
                  val isRead = cursor.getInt(4) != 0
                  val existing = threads[threadId]
                  if (existing == null) {
                    if (threads.size >= limit * 2) continue
                    val accum =
                        ThreadAccum(
                            threadId = threadId,
                            address = address,
                            snippet = CommsPolicy.clipField(body, 160),
                            dateMs = dateMs,
                            unreadCount = if (isRead) 0 else 1,
                        )
                    if (address.isNotEmpty()) accum.addresses.add(address)
                    threads[threadId] = accum
                  } else {
                    if (address.isNotEmpty()) existing.addresses.add(address)
                    if (!isRead) existing.unreadCount += 1
                  }
                }
              }

              // Also scan recent MMS rows so MMS-only / group MMS threads appear with participants.
              runCatching {
                PhoneTools.query(
                    context,
                    Telephony.Mms.CONTENT_URI,
                    arrayOf(
                        Telephony.Mms._ID,
                        Telephony.Mms.THREAD_ID,
                        Telephony.Mms.DATE,
                        Telephony.Mms.READ,
                    ),
                    null,
                    null,
                    "${Telephony.Mms.DATE} DESC",
                ) { cursor ->
                  var scanned = 0
                  while (cursor.moveToNext() && scanned < 300) {
                    scanned++
                    val mmsId = cursor.getLong(0)
                    val threadId = cursor.getLong(1).toString()
                    if (threadId == "0") continue
                    val dateMs = cursor.getLong(2) * 1000L
                    val isRead = cursor.getInt(3) != 0
                    val existing = threads[threadId]
                    if (existing == null && threads.size >= limit * 2) continue
                    val addrs = readMmsAddresses(context, mmsId)
                    val primaryAddr = addrs.firstOrNull().orEmpty()
                    if (existing == null) {
                      val (textBody, parts) = readMmsPartsMetadata(context, mmsId)
                      val snippetText =
                          when {
                            textBody.isNotBlank() -> CommsPolicy.clipField(textBody, 160)
                            parts.any { it.mime.startsWith("image/") } -> "[Photo]"
                            else -> "[MMS]"
                          }
                      val accum =
                          ThreadAccum(
                              threadId = threadId,
                              address = primaryAddr,
                              snippet = snippetText,
                              dateMs = dateMs,
                              unreadCount = if (isRead) 0 else 1,
                          )
                      accum.addresses.addAll(addrs)
                      threads[threadId] = accum
                    } else {
                      existing.addresses.addAll(addrs)
                      if (existing.address.isEmpty() && primaryAddr.isNotEmpty()) {
                        existing.address = primaryAddr
                      }
                      if (dateMs > existing.dateMs) {
                        val (textBody, parts) = readMmsPartsMetadata(context, mmsId)
                        existing.dateMs = dateMs
                        existing.snippet =
                            when {
                              textBody.isNotBlank() -> CommsPolicy.clipField(textBody, 160)
                              parts.any { it.mime.startsWith("image/") } -> "[Photo]"
                              else -> "[MMS]"
                            }
                      }
                      if (!isRead) existing.unreadCount += 1
                    }
                  }
                }
              }

              val nameCache = HashMap<String, String?>()
              val rows = JSONArray()
              threads.values
                  .sortedByDescending { it.dateMs }
                  .take(limit)
                  .forEach { t ->
                    val contactName =
                        if (t.addresses.size <= 1) {
                          nameCache.getOrPut(t.address) {
                            ContactsLookup.resolveName(context, t.address)
                          }
                        } else {
                          t.addresses
                              .mapNotNull { addr ->
                                nameCache.getOrPut(addr) {
                                  ContactsLookup.resolveName(context, addr)
                                } ?: addr.takeIf { it.isNotEmpty() }
                              }
                              .joinToString(", ")
                              .takeIf { it.isNotBlank() }
                        }
                    val obj =
                        JSONObject()
                            .put("thread_id", t.threadId)
                            .put("address", t.address)
                            .put("contact_name", contactName.orEmpty())
                            .put("snippet", t.snippet)
                            .put("date", PhoneTools.iso(t.dateMs))
                            .put("date_ms", t.dateMs)
                            .put("unread_count", t.unreadCount)
                    if (t.addresses.size > 1) {
                      val addrArr = JSONArray()
                      t.addresses.forEach { addrArr.put(it) }
                      obj.put("addresses", addrArr)
                    }
                    rows.put(obj)
                  }
              ToolResult(JSONObject().put("threads", rows).put("count", rows.length()).toString())
            }
      }

  // --- sms.thread -------------------------------------------------------

  private data class MmsPartMeta(
      val partId: String,
      val mime: String,
      val size: Long,
  )

  private data class ThreadMsg(
      val id: String,
      val kind: String,
      val address: String,
      val addresses: List<String> = emptyList(),
      val body: String,
      val dateMs: Long,
      val direction: String,
      val read: Boolean,
      val mmsParts: List<MmsPartMeta> = emptyList(),
  )

  private fun smsThread(context: Context): PhoneTool =
      tool(
          name = "sms.thread",
          tier = ToolTier.Read,
          description =
              "Reads messages in one SMS/MMS thread (paginated with limit and optional before_ms), " +
                  "including MMS part_id/mime/size metadata without inline binary blobs.",
          inputSchema =
              """
              {"type":"object","required":["thread_id"],"properties":{
                "thread_id":{"type":"string","description":"Conversation thread_id from sms.threads"},
                "limit":{"type":"integer","description":"Max messages to return (default 50, max 200)"},
                "before_ms":{"type":"integer","description":"Only messages older than this epoch-millis cursor"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val threadId = args.optString("thread_id").trim()
        if (threadId.isBlank() || threadId.toLongOrNull() == null) {
          return@tool ToolResult("valid numeric \"thread_id\" is required", isError = true)
        }
        PhoneTools.requirePermission(context, "read_sms")
            ?: run {
              val limit = args.optInt("limit", DEFAULT_MESSAGES).coerceIn(1, MAX_MESSAGES)
              val beforeMs =
                  if (args.has("before_ms") && !args.isNull("before_ms"))
                      args.optLong("before_ms", 0L)
                  else 0L
              val collected = ArrayList<ThreadMsg>()

              val smsSel =
                  if (beforeMs > 0L) "${Telephony.Sms.THREAD_ID} = ? AND ${Telephony.Sms.DATE} < ?"
                  else "${Telephony.Sms.THREAD_ID} = ?"
              val smsArgs =
                  if (beforeMs > 0L) arrayOf(threadId, beforeMs.toString()) else arrayOf(threadId)

              PhoneTools.query(
                  context,
                  Telephony.Sms.CONTENT_URI,
                  arrayOf(
                      Telephony.Sms._ID,
                      Telephony.Sms.ADDRESS,
                      Telephony.Sms.BODY,
                      Telephony.Sms.DATE,
                      Telephony.Sms.TYPE,
                      Telephony.Sms.READ,
                  ),
                  smsSel,
                  smsArgs,
                  "${Telephony.Sms.DATE} DESC",
              ) { cursor ->
                var count = 0
                while (count < limit && cursor.moveToNext()) {
                  val msgType = cursor.getInt(4)
                  val direction =
                      if (msgType == Telephony.Sms.MESSAGE_TYPE_INBOX) "incoming" else "outgoing"
                  collected.add(
                      ThreadMsg(
                          id = "sms-${cursor.getLong(0)}",
                          kind = "sms",
                          address = cursor.getString(1).orEmpty(),
                          body = cursor.getString(2).orEmpty(),
                          dateMs = cursor.getLong(3),
                          direction = direction,
                          read = cursor.getInt(5) != 0,
                      ))
                  count++
                }
              }

              // Include MMS messages with part_id/MIME/size metadata (no binary payloads).
              val beforeSec = beforeMs / 1000L
              val mmsSel =
                  if (beforeMs > 0L) "${Telephony.Mms.THREAD_ID} = ? AND ${Telephony.Mms.DATE} < ?"
                  else "${Telephony.Mms.THREAD_ID} = ?"
              val mmsArgs =
                  if (beforeMs > 0L) arrayOf(threadId, beforeSec.toString()) else arrayOf(threadId)

              PhoneTools.query(
                  context,
                  Telephony.Mms.CONTENT_URI,
                  arrayOf(
                      Telephony.Mms._ID,
                      Telephony.Mms.DATE,
                      Telephony.Mms.MESSAGE_BOX,
                      Telephony.Mms.READ,
                  ),
                  mmsSel,
                  mmsArgs,
                  "${Telephony.Mms.DATE} DESC",
              ) { cursor ->
                var count = 0
                while (count < limit && cursor.moveToNext()) {
                  val mmsId = cursor.getLong(0)
                  val dateMs = cursor.getLong(1) * 1000L
                  val box = cursor.getInt(2)
                  val direction =
                      if (box == Telephony.Mms.MESSAGE_BOX_INBOX) "incoming" else "outgoing"
                  val (textBody, parts) = readMmsPartsMetadata(context, mmsId)
                  val mmsAddrs = readMmsAddresses(context, mmsId)
                  collected.add(
                      ThreadMsg(
                          id = "mms-$mmsId",
                          kind = "mms",
                          address = mmsAddrs.firstOrNull().orEmpty(),
                          addresses = mmsAddrs,
                          body = textBody,
                          dateMs = dateMs,
                          direction = direction,
                          read = cursor.getInt(3) != 0,
                          mmsParts = parts,
                      ))
                  count++
                }
              }

              val sortedNewest = collected.sortedByDescending { it.dateMs }.take(limit).reversed()
              val rows = JSONArray()
              sortedNewest.forEach { msg ->
                val obj =
                    JSONObject()
                        .put("id", msg.id)
                        .put("kind", msg.kind)
                        .put("address", msg.address)
                        .put("body", msg.body)
                        .put("date", PhoneTools.iso(msg.dateMs))
                        .put("date_ms", msg.dateMs)
                        .put("direction", msg.direction)
                        .put("read", msg.read)
                if (msg.addresses.size > 1) {
                  val addrsArr = JSONArray()
                  msg.addresses.forEach { addrsArr.put(it) }
                  obj.put("addresses", addrsArr)
                }
                if (msg.mmsParts.isNotEmpty()) {
                  val partsArr = JSONArray()
                  msg.mmsParts.forEach { part ->
                    partsArr.put(
                        JSONObject()
                            .put("part_id", part.partId)
                            .put("mime", part.mime)
                            .put("size", part.size))
                  }
                  obj.put("mms_parts", partsArr)
                }
                rows.put(obj)
              }
              ToolResult(
                  JSONObject()
                      .put("thread_id", threadId)
                      .put("messages", rows)
                      .put("count", rows.length())
                      .toString())
            }
      }

  private fun readMmsAddresses(context: Context, mmsId: Long): List<String> {
    val out = ArrayList<String>()
    val seen = HashSet<String>()
    runCatching {
      PhoneTools.query(
          context,
          Uri.parse("content://mms/$mmsId/addr"),
          arrayOf("address"),
          null,
          null,
          null,
      ) { cursor ->
        while (cursor.moveToNext()) {
          val addr = cursor.getString(0).orEmpty().trim()
          if (addr.isNotEmpty() &&
              !addr.equals("insert-address-token", ignoreCase = true) &&
              seen.add(addr)) {
            out.add(addr)
          }
        }
      }
    }
    return out
  }

  private fun readMmsPartsMetadata(
      context: Context,
      mmsId: Long,
  ): Pair<String, List<MmsPartMeta>> {
    val parts = ArrayList<MmsPartMeta>()
    val textParts = ArrayList<String>()
    PhoneTools.query(
        context,
        Uri.parse("content://mms/part"),
        arrayOf("_id", "ct", "text", "_size"),
        "mid = ?",
        arrayOf(mmsId.toString()),
        null,
    ) { cursor ->
      while (cursor.moveToNext()) {
        val partId = cursor.getLong(0).toString()
        val mime = cursor.getString(1).orEmpty().ifBlank { "application/octet-stream" }
        val txt = cursor.getString(2).orEmpty()
        val size = cursor.getLong(3)
        if (mime == "text/plain" && txt.isNotBlank()) {
          textParts.add(txt)
        }
        parts.add(MmsPartMeta(partId = partId, mime = mime, size = size))
      }
    }
    return textParts.joinToString("\n") to parts
  }

  // --- sms.attachment ---------------------------------------------------

  private fun smsAttachment(context: Context): PhoneTool =
      tool(
          name = "sms.attachment",
          tier = ToolTier.Read,
          description =
              "Reads an MMS image attachment part by part_id (PNG, JPEG, GIF, or WebP, bounded <= 5 MiB base64). " +
                  BridgePolicy.UNTRUSTED,
          inputSchema =
              """
              {"type":"object","required":["part_id"],"properties":{
                "part_id":{"type":"string","description":"Numeric MMS part_id from sms.thread mms_parts"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        val partId =
            CommsPolicy.parseNumericPartId(args.optString("part_id"))
                ?: return@tool ToolResult("valid numeric \"part_id\" is required", isError = true)
        PhoneTools.requirePermission(context, "read_sms")
            ?: run {
              val partUri = Uri.parse("content://mms/part/$partId")
              var rawMime: String? = null
              PhoneTools.query(
                  context,
                  partUri,
                  arrayOf("_id", "ct"),
                  null,
                  null,
                  null,
              ) { cursor ->
                if (cursor.moveToFirst()) {
                  rawMime = cursor.getString(1)
                }
              }
              val normalizedMime =
                  CommsPolicy.normalizeMmsImageMime(rawMime)
                      ?: return@tool ToolResult(
                          if (rawMime == null) "MMS part $partId not found."
                          else "Unsupported MMS part MIME '${rawMime.orEmpty()}'.",
                          isError = true,
                      )
              val bytes =
                  runCatching {
                        context.contentResolver.openInputStream(partUri)?.use { stream ->
                          val out = ByteArrayOutputStream()
                          val buf = ByteArray(16 * 1024)
                          var total = 0
                          while (true) {
                            val n = stream.read(buf)
                            if (n < 0) break
                            total += n
                            if (total > CommsPolicy.MAX_MMS_ATTACHMENT_RAW_BYTES) {
                              return@tool ToolResult(
                                  "MMS attachment exceeds 5 MiB base64 limit.",
                                  isError = true,
                              )
                            }
                            out.write(buf, 0, n)
                          }
                          out.toByteArray()
                        }
                      }
                      .getOrElse { failure ->
                        return@tool ToolResult(
                            "Could not read MMS part $partId: ${failure.message}",
                            isError = true,
                        )
                      }
                      ?: return@tool ToolResult(
                          "MMS part $partId stream is unavailable.",
                          isError = true,
                      )
              val validMime =
                  ContinuityPolicy.validateImageBytes(normalizedMime, bytes, allowGifWebp = true)
                      .getOrElse { err ->
                        return@tool ToolResult(
                            err.message ?: "Invalid MMS image payload.",
                            isError = true,
                        )
                      }
              val b64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
              if (b64.length > CommsPolicy.MAX_MMS_ATTACHMENT_BASE64_CHARS) {
                return@tool ToolResult(
                    "MMS attachment exceeds 5 MiB base64 limit.",
                    isError = true,
                )
              }
              ToolResult(
                  JSONObject()
                      .put("part_id", partId)
                      .put("mime", validMime)
                      .put("bytes", bytes.size)
                      .put("base64", b64)
                      .toString())
            }
      }

  // --- contacts.list ----------------------------------------------------

  private class ListedContact(
      val id: Long,
      val name: String,
      val photoHash: String,
      val numbers: MutableList<String> = mutableListOf(),
      val emails: MutableList<String> = mutableListOf(),
  )

  private fun contactsList(context: Context): PhoneTool =
      tool(
          name = "contacts.list",
          tier = ToolTier.Read,
          description =
              "Lists contacts paginated by offset and limit with name, normalized phone numbers, " +
                  "emails, and thumbnail photo hash.",
          inputSchema =
              """
              {"type":"object","properties":{
                "limit":{"type":"integer","description":"Max contacts (default 50, max 200)"},
                "offset":{"type":"integer","description":"Zero-based offset (default 0)"}
              }}
              """
                  .trimIndent(),
      ) { args ->
        PhoneTools.requirePermission(context, "read_contacts")
            ?: run {
              val limit = args.optInt("limit", DEFAULT_CONTACTS).coerceIn(1, MAX_CONTACTS)
              val offset = args.optInt("offset", 0).coerceAtLeast(0)
              val contacts = LinkedHashMap<Long, ListedContact>()
              val targetCount = offset + limit

              PhoneTools.query(
                  context,
                  ContactsContract.Data.CONTENT_URI,
                  arrayOf(
                      ContactsContract.Data.CONTACT_ID,
                      ContactsContract.Data.DISPLAY_NAME,
                      ContactsContract.Data.MIMETYPE,
                      ContactsContract.Data.DATA1,
                      ContactsContract.Data.PHOTO_THUMBNAIL_URI,
                  ),
                  "${ContactsContract.Data.MIMETYPE} IN (?,?)",
                  arrayOf(
                      ContactsContract.CommonDataKinds.Phone.CONTENT_ITEM_TYPE,
                      ContactsContract.CommonDataKinds.Email.CONTENT_ITEM_TYPE,
                  ),
                  ContactsContract.Data.DISPLAY_NAME,
              ) { cursor ->
                while (cursor.moveToNext()) {
                  val id = cursor.getLong(0)
                  if (contacts.size >= targetCount && id !in contacts) break
                  val entry =
                      contacts.getOrPut(id) {
                        val thumb = cursor.getString(4).orEmpty()
                        val hash = if (thumb.isNotBlank()) ContinuityPolicy.sha256Hex(thumb) else ""
                        ListedContact(
                            id = id,
                            name = cursor.getString(1).orEmpty(),
                            photoHash = hash,
                        )
                      }
                  val value = cursor.getString(3).orEmpty().trim()
                  if (value.isBlank()) continue
                  if (cursor.getString(2) ==
                      ContactsContract.CommonDataKinds.Phone.CONTENT_ITEM_TYPE) {
                    if (value !in entry.numbers) entry.numbers += value
                  } else if (value !in entry.emails) {
                    entry.emails += value
                  }
                }
              }

              val page = contacts.values.drop(offset).take(limit)
              val rows = JSONArray()
              page.forEach { c ->
                val obj =
                    JSONObject()
                        .put("id", c.id.toString())
                        .put("name", c.name)
                        .put("numbers", JSONArray(c.numbers))
                        .put("emails", JSONArray(c.emails))
                if (c.photoHash.isNotEmpty()) {
                  obj.put("photo_hash", c.photoHash)
                }
                rows.put(obj)
              }
              ToolResult(JSONObject().put("contacts", rows).put("count", rows.length()).toString())
            }
      }
}
