// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package dev.vitruvian.remote.files

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.util.Base64
import dev.vitruvian.remote.bridge.PhoneTool
import dev.vitruvian.remote.bridge.ToolResult
import dev.vitruvian.remote.bridge.tool
import dev.vitruvian.remote.state.SafRootSummary
import dev.vitruvian.remote.state.Slice4Policy
import dev.vitruvian.remote.state.ToolTier
import java.io.FileOutputStream
import org.json.JSONArray
import org.json.JSONObject

/**
 * SAF-scoped Phone File Browser (`sftp`-equivalent) backed strictly by Android Storage Access
 * Framework `ACTION_OPEN_DOCUMENT_TREE` persisted URI grants.
 */
public object SafFileTools {

  private const val ERR_NO_ROOTS: String =
      "No phone folders shared. On the phone: Settings → Phone bridge → Shared Phone Folders (SAF) → Add folder."

  public fun all(context: Context): List<PhoneTool> =
      listOf(
          roots(context),
          list(context),
          stat(context),
          read(context),
          write(context),
          delete(context),
      )

  public fun listGrantedRoots(context: Context): List<SafRootSummary> {
    val resolver = context.contentResolver
    return resolver.persistedUriPermissions
        .filter { it.isReadPermission && DocumentsContract.isTreeUri(it.uri) }
        .map { perm ->
          val uriStr = perm.uri.toString()
          val rootId = Slice4Policy.rootIdForTreeUri(uriStr)
          val display =
              resolveTreeDisplayName(resolver, perm.uri) ?: perm.uri.lastPathSegment ?: rootId
          SafRootSummary(
              rootId = rootId,
              displayName = display,
              treeUriHash = Slice4Policy.sha256Hex(uriStr).take(16),
              writable = perm.isWritePermission,
          )
        }
        .sortedBy { it.displayName.lowercase() }
  }

  public fun persistTreeGrant(context: Context, treeUri: Uri): SafRootSummary? {
    if (!DocumentsContract.isTreeUri(treeUri)) return null
    val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
    runCatching { context.contentResolver.takePersistableUriPermission(treeUri, flags) }
        .onFailure {
          runCatching {
            context.contentResolver.takePersistableUriPermission(
                treeUri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
          }
        }
    val rootId = Slice4Policy.rootIdForTreeUri(treeUri.toString())
    return listGrantedRoots(context).firstOrNull { it.rootId == rootId }
  }

  public fun revokeTreeGrant(context: Context, rootId: String): Boolean {
    val resolver = context.contentResolver
    val match =
        resolver.persistedUriPermissions.firstOrNull {
          Slice4Policy.rootIdForTreeUri(it.uri.toString()) == rootId
        } ?: return false
    val flags =
        (if (match.isReadPermission) Intent.FLAG_GRANT_READ_URI_PERMISSION else 0) or
            (if (match.isWritePermission) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0)
    runCatching { resolver.releasePersistableUriPermission(match.uri, flags) }
    return true
  }

  private fun findTreeGrant(
      context: Context,
      rootId: String,
  ): Pair<Uri, Boolean>? {
    val perm =
        context.contentResolver.persistedUriPermissions.firstOrNull {
          it.isReadPermission &&
              DocumentsContract.isTreeUri(it.uri) &&
              Slice4Policy.rootIdForTreeUri(it.uri.toString()) == rootId
        } ?: return null
    return perm.uri to perm.isWritePermission
  }

  private data class SafDocMeta(
      val uri: Uri,
      val docId: String,
      val name: String,
      val isDir: Boolean,
      val size: Long,
      val mime: String,
      val modifiedMs: Long,
  )

  private fun resolveTreeDisplayName(resolver: ContentResolver, treeUri: Uri): String? {
    val docId =
        runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: return null
    val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
    return queryDocMeta(resolver, treeUri, docUri)?.name
  }

  private fun queryDocMeta(
      resolver: ContentResolver,
      treeUri: Uri,
      docUri: Uri,
  ): SafDocMeta? {
    val projection =
        arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
    return runCatching {
          resolver.query(docUri, projection, null, null, null)?.use { cursor ->
            if (!cursor.moveToFirst()) return@use null
            val docId = cursor.getString(0) ?: return@use null
            val name = cursor.getString(1) ?: ""
            val mime = cursor.getString(2) ?: "application/octet-stream"
            val size = if (cursor.isNull(3)) 0L else cursor.getLong(3)
            val mod = if (cursor.isNull(4)) 0L else cursor.getLong(4)
            SafDocMeta(
                uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId),
                docId = docId,
                name = name,
                isDir = mime == DocumentsContract.Document.MIME_TYPE_DIR,
                size = size.coerceAtLeast(0L),
                mime = mime,
                modifiedMs = mod.coerceAtLeast(0L),
            )
          }
        }
        .getOrNull()
  }

  private fun listChildren(
      resolver: ContentResolver,
      treeUri: Uri,
      parentDocId: String,
  ): List<SafDocMeta> {
    val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
    val projection =
        arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
    val out = mutableListOf<SafDocMeta>()
    resolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
      while (cursor.moveToNext()) {
        val docId = cursor.getString(0) ?: continue
        val name = cursor.getString(1) ?: continue
        val mime = cursor.getString(2) ?: "application/octet-stream"
        val size = if (cursor.isNull(3)) 0L else cursor.getLong(3)
        val mod = if (cursor.isNull(4)) 0L else cursor.getLong(4)
        out.add(
            SafDocMeta(
                uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId),
                docId = docId,
                name = name,
                isDir = mime == DocumentsContract.Document.MIME_TYPE_DIR,
                size = size.coerceAtLeast(0L),
                mime = mime,
                modifiedMs = mod.coerceAtLeast(0L),
            ),
        )
      }
    }
    return out.sortedWith(compareBy<SafDocMeta> { !it.isDir }.thenBy { it.name.lowercase() })
  }

  private fun resolveDocAtPath(
      resolver: ContentResolver,
      treeUri: Uri,
      relPath: String,
  ): SafDocMeta? {
    val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
    val rootUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocId)
    var current = queryDocMeta(resolver, treeUri, rootUri) ?: return null
    if (relPath.isEmpty()) return current
    for (segment in relPath.split('/')) {
      if (!current.isDir) return null
      val next =
          listChildren(resolver, treeUri, current.docId).firstOrNull { it.name == segment }
              ?: return null
      current = next
    }
    return current
  }

  private fun roots(context: Context): PhoneTool =
      tool(
          name = "files.roots",
          tier = ToolTier.Read,
          description =
              "Lists user-granted SAF (ACTION_OPEN_DOCUMENT_TREE) shared phone folder roots.",
      ) {
        val items = listGrantedRoots(context)
        val arr = JSONArray()
        for (item in items) {
          arr.put(
              JSONObject()
                  .put("root_id", item.rootId)
                  .put("display_name", item.displayName)
                  .put("tree_uri_hash", item.treeUriHash)
                  .put("writable", item.writable),
          )
        }
        ToolResult(JSONObject().put("roots", arr).toString())
      }

  private fun list(context: Context): PhoneTool =
      tool(
          name = "files.list",
          tier = ToolTier.Read,
          description = "Lists entries in a shared phone SAF folder (root_id, path).",
          inputSchema =
              """{"type":"object","properties":{"root_id":{"type":"string"},"path":{"type":"string"}},"required":["root_id"]}""",
      ) { args ->
        val rootId = args.optString("root_id").trim()
        val relPath =
            Slice4Policy.canonicalizeRelativePath(args.optString("path"), false)
                ?: return@tool ToolResult(
                    "invalid path (traversal or control chars rejected)", true)
        val (treeUri, _) =
            findTreeGrant(context, rootId)
                ?: return@tool ToolResult(
                    if (listGrantedRoots(context).isEmpty()) ERR_NO_ROOTS
                    else "unknown root_id: $rootId",
                    true,
                )
        val resolver = context.contentResolver
        val target =
            resolveDocAtPath(resolver, treeUri, relPath)
                ?: return@tool ToolResult("path not found: $relPath", true)
        if (!target.isDir) {
          return@tool ToolResult("not a directory: $relPath", true)
        }
        val entries = listChildren(resolver, treeUri, target.docId)
        val arr = JSONArray()
        for (entry in entries) {
          arr.put(
              JSONObject()
                  .put("name", entry.name)
                  .put("is_dir", entry.isDir)
                  .put("size", entry.size)
                  .put("mime", entry.mime)
                  .put("modified_ms", entry.modifiedMs),
          )
        }
        ToolResult(
            JSONObject().put("root_id", rootId).put("path", relPath).put("entries", arr).toString(),
        )
      }

  private fun stat(context: Context): PhoneTool =
      tool(
          name = "files.stat",
          tier = ToolTier.Read,
          description = "Returns metadata for one file or directory under a shared phone SAF root.",
          inputSchema =
              """{"type":"object","properties":{"root_id":{"type":"string"},"path":{"type":"string"}},"required":["root_id","path"]}""",
      ) { args ->
        val rootId = args.optString("root_id").trim()
        val relPath =
            Slice4Policy.canonicalizeRelativePath(args.optString("path"), false)
                ?: return@tool ToolResult("invalid path", true)
        val (treeUri, _) =
            findTreeGrant(context, rootId)
                ?: return@tool ToolResult("unknown root_id: $rootId", true)
        val target =
            resolveDocAtPath(context.contentResolver, treeUri, relPath)
                ?: return@tool ToolResult("path not found: $relPath", true)
        ToolResult(
            JSONObject()
                .put("root_id", rootId)
                .put("path", relPath)
                .put("name", target.name)
                .put("is_dir", target.isDir)
                .put("size", target.size)
                .put("mime", target.mime)
                .put("modified_ms", target.modifiedMs)
                .toString(),
        )
      }

  private fun read(context: Context): PhoneTool =
      tool(
          name = "files.read",
          tier = ToolTier.Read,
          description =
              "Reads a base64 chunk (<= 1 MiB) from a file under a shared phone SAF root.",
          inputSchema =
              """{"type":"object","properties":{"root_id":{"type":"string"},"path":{"type":"string"},"offset":{"type":"integer"},"length":{"type":"integer"}},"required":["root_id","path"]}""",
      ) { args ->
        val rootId = args.optString("root_id").trim()
        val relPath =
            Slice4Policy.canonicalizeRelativePath(args.optString("path"), true)
                ?: return@tool ToolResult("invalid path", true)
        val offset = args.optLong("offset", 0L).coerceAtLeast(0L)
        val length =
            args
                .optInt("length", Slice4Policy.MAX_SAF_READ_CHUNK_BYTES)
                .coerceIn(1, Slice4Policy.MAX_SAF_READ_CHUNK_BYTES)
        if (offset >= Slice4Policy.MAX_SAF_TRANSFER_BYTES) {
          return@tool ToolResult("offset exceeds 256 MiB transfer cap", true)
        }
        val (treeUri, _) =
            findTreeGrant(context, rootId)
                ?: return@tool ToolResult("unknown root_id: $rootId", true)
        val resolver = context.contentResolver
        val target =
            resolveDocAtPath(resolver, treeUri, relPath)
                ?: return@tool ToolResult("path not found: $relPath", true)
        if (target.isDir) {
          return@tool ToolResult("cannot read directory: $relPath", true)
        }
        val buf = ByteArray(length)
        var readTotal = 0
        var eof = false
        resolver.openInputStream(target.uri)?.use { stream ->
          var remainingSkip = offset
          while (remainingSkip > 0) {
            val skipped = stream.skip(remainingSkip)
            if (skipped <= 0) {
              if (stream.read() == -1) {
                eof = true
                break
              }
              remainingSkip -= 1
            } else {
              remainingSkip -= skipped
            }
          }
          if (!eof) {
            while (readTotal < length) {
              val n = stream.read(buf, readTotal, length - readTotal)
              if (n < 0) {
                eof = true
                break
              }
              readTotal += n
            }
          }
        } ?: return@tool ToolResult("unable to open file for reading", true)

        val chunk = if (readTotal == buf.size) buf else buf.copyOf(readTotal)
        val b64 = Base64.encodeToString(chunk, Base64.NO_WRAP)
        ToolResult(
            JSONObject()
                .put("root_id", rootId)
                .put("path", relPath)
                .put("offset", offset)
                .put("bytes_read", readTotal)
                .put("eof", eof || (target.size > 0 && offset + readTotal >= target.size))
                .put("data_base64", b64)
                .toString(),
        )
      }

  private fun write(context: Context): PhoneTool =
      tool(
          name = "files.write",
          tier = ToolTier.Act,
          description =
              "Writes or appends a chunk (<= 256 MiB total) to a file under a writable shared phone SAF root.",
          inputSchema =
              """{"type":"object","properties":{"root_id":{"type":"string"},"path":{"type":"string"},"offset":{"type":"integer"},"truncate":{"type":"boolean"},"data_base64":{"type":"string"}},"required":["root_id","path","data_base64"]}""",
      ) { args ->
        val rootId = args.optString("root_id").trim()
        val relPath =
            Slice4Policy.canonicalizeRelativePath(args.optString("path"), true)
                ?: return@tool ToolResult("invalid path", true)
        val offset = args.optLong("offset", 0L).coerceAtLeast(0L)
        val truncate = args.optBoolean("truncate", offset == 0L)
        val b64 = args.optString("data_base64")
        val bytes =
            runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull()
                ?: return@tool ToolResult("invalid base64 payload", true)
        if (offset + bytes.size > Slice4Policy.MAX_SAF_TRANSFER_BYTES) {
          return@tool ToolResult("write exceeds 256 MiB transfer cap", true)
        }
        val (treeUri, writable) =
            findTreeGrant(context, rootId)
                ?: return@tool ToolResult("unknown root_id: $rootId", true)
        if (!writable) {
          return@tool ToolResult("SAF root $rootId is read-only", true)
        }

        val resolver = context.contentResolver
        val parts = relPath.split('/')
        val fileName =
            Slice4Policy.sanitizeFilename(parts.last())
                ?: return@tool ToolResult("invalid filename", true)
        val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
        var parentDoc =
            queryDocMeta(
                resolver, treeUri, DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocId))
                ?: return@tool ToolResult("unable to access SAF root", true)

        for (dirName in parts.dropLast(1)) {
          val safeDir =
              Slice4Policy.sanitizeFilename(dirName)
                  ?: return@tool ToolResult("invalid directory name", true)
          val existing =
              listChildren(resolver, treeUri, parentDoc.docId).firstOrNull { it.name == safeDir }
          parentDoc =
              if (existing != null) {
                if (!existing.isDir) return@tool ToolResult("path segment $safeDir is a file", true)
                existing
              } else {
                val createdUri =
                    DocumentsContract.createDocument(
                        resolver,
                        parentDoc.uri,
                        DocumentsContract.Document.MIME_TYPE_DIR,
                        safeDir,
                    ) ?: return@tool ToolResult("failed to create directory $safeDir", true)
                queryDocMeta(resolver, treeUri, createdUri)
                    ?: return@tool ToolResult("failed to stat created directory $safeDir", true)
              }
        }

        val existingFile =
            listChildren(resolver, treeUri, parentDoc.docId).firstOrNull { it.name == fileName }
        val fileUri =
            if (existingFile != null) {
              if (existingFile.isDir) return@tool ToolResult("target is a directory", true)
              existingFile.uri
            } else {
              DocumentsContract.createDocument(
                  resolver,
                  parentDoc.uri,
                  "application/octet-stream",
                  fileName,
              ) ?: return@tool ToolResult("failed to create file $fileName", true)
            }

        val mode = if (truncate && offset == 0L) "wt" else "rw"
        resolver.openFileDescriptor(fileUri, mode)?.use { pfd ->
          FileOutputStream(pfd.fileDescriptor).use { fos ->
            if (!truncate || offset > 0L) {
              fos.channel.position(offset)
            }
            fos.write(bytes)
            fos.fd.sync()
          }
        } ?: return@tool ToolResult("unable to open SAF file descriptor", true)

        ToolResult(
            JSONObject()
                .put("ok", true)
                .put("root_id", rootId)
                .put("path", relPath)
                .put("bytes_written", bytes.size)
                .toString(),
        )
      }

  private fun delete(context: Context): PhoneTool =
      tool(
          name = "files.delete",
          tier = ToolTier.Outbound,
          description = "Deletes a file or folder inside a shared phone SAF root (destructive).",
          inputSchema =
              """{"type":"object","properties":{"root_id":{"type":"string"},"path":{"type":"string"}},"required":["root_id","path"]}""",
      ) { args ->
        val rootId = args.optString("root_id").trim()
        val relPath =
            Slice4Policy.canonicalizeRelativePath(args.optString("path"), true)
                ?: return@tool ToolResult("invalid path", true)
        val (treeUri, writable) =
            findTreeGrant(context, rootId)
                ?: return@tool ToolResult("unknown root_id: $rootId", true)
        if (!writable) {
          return@tool ToolResult("SAF root $rootId is read-only", true)
        }
        val resolver = context.contentResolver
        val target =
            resolveDocAtPath(resolver, treeUri, relPath)
                ?: return@tool ToolResult("path not found: $relPath", true)
        val deleted =
            runCatching { DocumentsContract.deleteDocument(resolver, target.uri) }
                .getOrDefault(false)
        if (!deleted) {
          return@tool ToolResult("failed to delete $relPath", true)
        }
        ToolResult(
            JSONObject()
                .put("ok", true)
                .put("root_id", rootId)
                .put("path", relPath)
                .put("deleted", true)
                .toString(),
        )
      }
}
