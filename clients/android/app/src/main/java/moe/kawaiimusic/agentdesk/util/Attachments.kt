package moe.kawaiimusic.agentdesk.util

import android.content.ContentResolver
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.util.Base64
import moe.kawaiimusic.agentdesk.data.ChatAttachment
import moe.kawaiimusic.agentdesk.data.ReceiptImage
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.math.max
import kotlin.math.roundToInt

// チャットの添付・レシート画像の検証と送信用の変換（clients/pwa/src/utils/chatAttachments.ts・receiptImage.ts と同じ規則）。

/** 1 回に添付できる数（サーバーの MAX_CHAT_ATTACHMENTS と同じ）。 */
const val MAX_CHAT_ATTACHMENTS = 4

/** 添付の合計サイズの上限。base64 で約 4/3 倍になってもリクエスト上限（10MB）に収まるようにする。 */
const val MAX_CHAT_ATTACHMENT_BYTES = 7L * 1024 * 1024

/** ファイル選択で選べる形式。 */
val CHAT_ATTACHMENT_MIME_TYPES = arrayOf("image/*", "audio/*", "video/*", "application/pdf", "text/plain")

/** サーバーが受け付けるレシート画像の形式（`ALLOWED_RECEIPT_MIME` と同じ）。 */
val RECEIPT_MIME_TYPES = listOf("image/png", "image/jpeg", "image/jpg", "image/webp", "image/heic", "image/heif", "image/gif")

/** 送信前に縮小する画像の長辺（px）。 */
private const val IMAGE_MAX_EDGE = 2000

/** 端末上のファイル（選んだ添付・撮影したレシート）。 */
data class LocalFile(val uri: Uri, val name: String, val mimeType: String, val size: Long)

/** 送信できる形式か（サーバーの CHAT_ATTACHMENT_MIME_* と同じ）。 */
fun isSupportedChatAttachment(mimeType: String): Boolean =
    mediaKind(mimeType) != MediaKind.File || mimeType in listOf("application/pdf", "text/plain")

/** ファイルの種類（表示の出し分け用）。 */
enum class MediaKind { Image, Audio, Video, File }

fun mediaKind(mimeType: String): MediaKind = when {
    mimeType.startsWith("image/") -> MediaKind.Image
    mimeType.startsWith("audio/") -> MediaKind.Audio
    mimeType.startsWith("video/") -> MediaKind.Video
    else -> MediaKind.File
}

/** 添付に追加できる形式と件数かを確かめる（[adding] は選んだファイルの形式）。問題があれば案内文、なければ null。 */
fun chatAttachmentError(currentCount: Int, adding: List<String>): String? {
    if (adding.any { !isSupportedChatAttachment(it) }) return "画像・音声・動画・PDF・テキストのファイルを選んでください。"
    if (currentCount + adding.size > MAX_CHAT_ATTACHMENTS) return "添付は $MAX_CHAT_ATTACHMENTS 件までです。"
    return null
}

/** 添付の合計が送れる大きさかを確かめる（[sizes] は [uploadSize]）。問題があれば案内文、なければ null。 */
fun chatAttachmentSizeError(sizes: List<Long>): String? =
    if (sizes.sum() > MAX_CHAT_ATTACHMENT_BYTES) "添付ファイルが大きすぎます（合計 7MB まで）。" else null

/** 実際に送る大きさ。縮小した画像は縮小した後、縮小しないものは元の大きさ。 */
fun uploadSize(originalSize: Long, jpeg: ByteArray?): Long = jpeg?.size?.toLong() ?: originalSize

/** アプリ内で撮った写真の置き場（ログアウトのときに消す）。`file_paths.xml` の `photos/` と同じ場所。 */
fun cameraPhotoDir(context: Context) = File(context.cacheDir, "photos")

/** 前の版がレシートの写真を置いていた場所（ログアウトのときに消す）。 */
fun legacyReceiptPhotoDir(context: Context) = File(context.cacheDir, "receipts")

/** 撮った写真を残しておく時間。送信・登録が済むまでは残し、たまり続けないように次に撮るときに消す。 */
const val CAMERA_PHOTO_KEEP_MILLIS = 24L * 60 * 60 * 1000

/** [dir] のファイルのうち、[now] より [keepMillis] 以上前に書いたものを消す。 */
fun deleteOldFiles(dir: File, now: Long, keepMillis: Long = CAMERA_PHOTO_KEEP_MILLIS) {
    dir.listFiles()?.forEach { if (it.isFile && now - it.lastModified() >= keepMillis) it.delete() }
}

/** 選んだファイルの名前・形式・大きさを調べる。 */
fun describeLocalFile(resolver: ContentResolver, uri: Uri): LocalFile {
    var name = uri.lastPathSegment ?: "file"
    var size = 0L
    resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) {
            val nameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            val sizeIndex = cursor.getColumnIndex(OpenableColumns.SIZE)
            if (nameIndex >= 0 && !cursor.isNull(nameIndex)) name = cursor.getString(nameIndex)
            if (sizeIndex >= 0 && !cursor.isNull(sizeIndex)) size = cursor.getLong(sizeIndex)
        }
    }
    val mimeType = resolver.getType(uri) ?: guessMimeType(name)
    return LocalFile(uri, name, mimeType, size)
}

private fun guessMimeType(name: String): String = when (name.substringAfterLast('.', "").lowercase()) {
    "jpg", "jpeg" -> "image/jpeg"
    "png" -> "image/png"
    "gif" -> "image/gif"
    "webp" -> "image/webp"
    "heic" -> "image/heic"
    "pdf" -> "application/pdf"
    "txt" -> "text/plain"
    "mp3" -> "audio/mpeg"
    "m4a" -> "audio/mp4"
    "wav" -> "audio/wav"
    "ogg" -> "audio/ogg"
    "mp4" -> "video/mp4"
    "webm" -> "video/webm"
    else -> "application/octet-stream"
}

/** JSON の本文に入れて送るための base64（改行なし）。 */
fun base64(bytes: ByteArray): String = Base64.encodeToString(bytes, Base64.NO_WRAP)

private fun readBytes(resolver: ContentResolver, uri: Uri): ByteArray =
    resolver.openInputStream(uri)?.use { it.readBytes() } ?: throw IllegalStateException("ファイルを読み込めませんでした。")

/**
 * 画像を長辺 `maxEdge` px 以下の JPEG に縮小する。端末が描画できない形式は null（元のファイルをそのまま使う）。
 * EXIF の向きは ImageDecoder（Android 9 以降）が反映する。
 */
fun downscaleImage(resolver: ContentResolver, uri: Uri, maxEdge: Int = IMAGE_MAX_EDGE, quality: Int = 85): ByteArray? {
    val bitmap: Bitmap = try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri)) { decoder, info, _ ->
                val longest = max(info.size.width, info.size.height)
                if (longest > maxEdge) {
                    val scale = maxEdge.toDouble() / longest
                    decoder.setTargetSize((info.size.width * scale).roundToInt(), (info.size.height * scale).roundToInt())
                }
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        } else {
            val decoded = resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it) } ?: return null
            val longest = max(decoded.width, decoded.height)
            if (longest > maxEdge) {
                val scale = maxEdge.toDouble() / longest
                Bitmap.createScaledBitmap(decoded, (decoded.width * scale).roundToInt(), (decoded.height * scale).roundToInt(), true)
            } else {
                decoded
            }
        }
    } catch (_: Exception) {
        return null
    }
    return ByteArrayOutputStream().use { out ->
        bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)
        out.toByteArray()
    }
}

/**
 * 静止画なら長辺 2000px の JPEG に縮小したもの。GIF（アニメーションを保つ）・画像以外・端末が描画できない形式は null
 * （元のファイルをそのまま送る）。
 */
private fun downscaleStillImage(resolver: ContentResolver, file: LocalFile): ByteArray? =
    if (file.mimeType.startsWith("image/") && file.mimeType != "image/gif") downscaleImage(resolver, file.uri) else null

/** 送信待ちの添付。[jpeg] は送信用に縮小したもの（元のファイルをそのまま送るなら null）。 */
class ChatUpload(val file: LocalFile, val jpeg: ByteArray?) {
    val size: Long get() = uploadSize(file.size, jpeg)
}

/** 選んだファイルを送信用に縮小する（送る大きさを確かめるために先に行い、結果をそのまま送る）。 */
fun prepareChatUpload(resolver: ContentResolver, file: LocalFile) = ChatUpload(file, downscaleStillImage(resolver, file))

/** 送信する形にする。 */
fun toChatAttachment(resolver: ContentResolver, upload: ChatUpload): ChatAttachment {
    val file = upload.file
    if (upload.jpeg != null) return ChatAttachment("${file.name.substringBeforeLast('.')}.jpg", "image/jpeg", base64(upload.jpeg))
    return ChatAttachment(file.name, file.mimeType, base64(readBytes(resolver, file.uri)))
}

/** レシート画像を送信用に縮小して base64 にする（OCR に十分な解像度まで縮めて JPEG で送る）。 */
fun prepareReceiptImage(resolver: ContentResolver, file: LocalFile): ReceiptImage {
    downscaleImage(resolver, file.uri)?.let { return ReceiptImage(base64(it), "image/jpeg") }
    return ReceiptImage(base64(readBytes(resolver, file.uri)), file.mimeType)
}

/** タイムラインの写真・動画を送信用に base64 にする（写真は長辺 2000px の JPEG に縮小）。`(base64, mimeType)`。 */
fun prepareTimelineMedia(resolver: ContentResolver, file: LocalFile): Pair<String, String> {
    downscaleStillImage(resolver, file)?.let { return base64(it) to "image/jpeg" }
    return base64(readBytes(resolver, file.uri)) to file.mimeType
}
