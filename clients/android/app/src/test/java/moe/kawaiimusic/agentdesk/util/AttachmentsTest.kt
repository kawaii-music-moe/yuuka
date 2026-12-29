package moe.kawaiimusic.agentdesk.util

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val MB = 1024L * 1024

class AttachmentsTest {
    @Test
    fun `画像・音声・動画と PDF・テキストだけを添付できる`() {
        listOf("image/png", "image/heic", "audio/mp4", "video/webm", "application/pdf", "text/plain").forEach {
            assertTrue(it, isSupportedChatAttachment(it))
        }
        listOf("application/zip", "text/html", "application/octet-stream", "x-image/png", "image", "").forEach {
            assertFalse(it, isSupportedChatAttachment(it))
        }
    }

    @Test
    fun `添付の形式と件数を確かめる`() {
        assertNull(chatAttachmentError(3, listOf("image/png")))
        assertEquals("添付は 4 件までです。", chatAttachmentError(3, listOf("image/png", "image/png")))
        assertEquals("画像・音声・動画・PDF・テキストのファイルを選んでください。", chatAttachmentError(0, listOf("image/png", "application/zip")))
    }

    @Test
    fun `添付の大きさは、縮小する画像は縮小した後、それ以外は元の大きさで確かめる`() {
        val photo = uploadSize(12 * MB, jpeg = ByteArray(MB.toInt()))
        val video = uploadSize(6 * MB, jpeg = null)
        assertNull(chatAttachmentSizeError(listOf(photo, video)))
        assertEquals("添付ファイルが大きすぎます（合計 7MB まで）。", chatAttachmentSizeError(listOf(photo, video, 1L)))
        assertEquals("添付ファイルが大きすぎます（合計 7MB まで）。", chatAttachmentSizeError(listOf(uploadSize(12 * MB, jpeg = null))))
    }

    @Test
    fun `種類は MIME の先頭で決める`() {
        assertEquals(MediaKind.Image, mediaKind("image/png"))
        assertEquals(MediaKind.Audio, mediaKind("audio/mpeg"))
        assertEquals(MediaKind.Video, mediaKind("video/mp4"))
        assertEquals(MediaKind.File, mediaKind("application/pdf"))
    }

    @Test
    fun `撮った写真は、残しておく時間を過ぎたものだけ消す`() {
        val dir = Files.createTempDirectory("photos").toFile()
        try {
            val now = 10 * CAMERA_PHOTO_KEEP_MILLIS
            val old = File(dir, "old.jpg").apply { writeText("x"); setLastModified(now - CAMERA_PHOTO_KEEP_MILLIS) }
            val recent = File(dir, "recent.jpg").apply { writeText("x"); setLastModified(now - CAMERA_PHOTO_KEEP_MILLIS + 1000) }
            deleteOldFiles(dir, now)
            assertFalse(old.exists())
            assertTrue(recent.exists())
            deleteOldFiles(File(dir, "missing"), now)
        } finally {
            dir.deleteRecursively()
        }
    }
}
