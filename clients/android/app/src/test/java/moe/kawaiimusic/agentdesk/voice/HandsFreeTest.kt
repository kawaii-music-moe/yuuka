package moe.kawaiimusic.agentdesk.voice

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HandsFreeTest {
    @Test
    fun loopsListenSendSpeak() {
        var phase = nextHandsFree(HandsFreePhase.Idle, HandsFreeEvent.Start)
        assertEquals(HandsFreePhase.Listening, phase)
        phase = nextHandsFree(phase, HandsFreeEvent.Heard("こんにちは"))
        assertEquals(HandsFreePhase.Sending, phase)
        phase = nextHandsFree(phase, HandsFreeEvent.Replied(speak = true))
        assertEquals(HandsFreePhase.Speaking, phase)
        phase = nextHandsFree(phase, HandsFreeEvent.Spoken)
        assertEquals(HandsFreePhase.Listening, phase)
        assertEquals(HandsFreePhase.Listening, nextHandsFree(HandsFreePhase.Sending, HandsFreeEvent.Replied(speak = false)))
    }

    @Test
    fun stopsOnSilenceStopLeaveError() {
        assertEquals(HandsFreePhase.Stopped, nextHandsFree(HandsFreePhase.Listening, HandsFreeEvent.Heard(" ")))
        for (event in listOf(HandsFreeEvent.Stop, HandsFreeEvent.Leave, HandsFreeEvent.Error)) {
            for (phase in listOf(HandsFreePhase.Listening, HandsFreePhase.Sending, HandsFreePhase.Speaking)) {
                assertEquals(HandsFreePhase.Stopped, nextHandsFree(phase, event))
            }
        }
        assertEquals(HandsFreePhase.Idle, nextHandsFree(HandsFreePhase.Idle, HandsFreeEvent.Stop))
    }

    @Test
    fun ignoresEventsWhileStopped() {
        assertEquals(HandsFreePhase.Stopped, nextHandsFree(HandsFreePhase.Stopped, HandsFreeEvent.Spoken))
        assertEquals(HandsFreePhase.Listening, nextHandsFree(HandsFreePhase.Stopped, HandsFreeEvent.Start))
        assertTrue(HandsFreePhase.Speaking.active)
        assertFalse(HandsFreePhase.Stopped.active)
    }
}
