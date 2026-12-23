package moe.kawaiimusic.agentdesk.util

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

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
    fun `種類は MIME の先頭で決める`() {
        assertEquals(MediaKind.Image, mediaKind("image/png"))
        assertEquals(MediaKind.Audio, mediaKind("audio/mpeg"))
        assertEquals(MediaKind.Video, mediaKind("video/mp4"))
        assertEquals(MediaKind.File, mediaKind("application/pdf"))
    }
}
