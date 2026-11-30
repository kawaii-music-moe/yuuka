package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.SharedNoteInput
import moe.kawaiimusic.agentdesk.ui.components.AccentBox
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.rememberSavedNotice
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

@Composable
fun NotesScreen(gateway: AgentGateway) {
    var note by remember { mutableStateOf<SharedNoteInput?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    var saveError by remember { mutableStateOf("") }
    val saved = rememberSavedNotice()
    val scope = rememberCoroutineScope()

    LaunchedEffect(Unit) {
        try {
            val result = gateway.getSharedNote()
            note = SharedNoteInput(result.title, result.body)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = "Shared note could not be loaded."
        } finally {
            loading = false
        }
    }

    fun save() {
        val current = note ?: return
        saveError = ""
        scope.launch {
            try {
                val result = gateway.saveSharedNote(current)
                note = SharedNoteInput(result.title, result.body)
                saved.show()
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                saveError = "Could not save the note. Please try again."
            }
        }
    }

    ScreenColumn {
        PageTitle("Shared note", "Persistent memory shared with the agent.") {
            Button(onClick = ::save, enabled = note != null) { Text("Save") }
        }
        PageState(loading, error)
        val current = note ?: return@ScreenColumn
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            AccentBox { Text("Changes are saved to the agent's shared memory.", fontSize = 13.sp, color = AgentColors.TextMedium) }
            OutlinedTextField(current.title, { note = current.copy(title = it) }, label = { Text("Title") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            OutlinedTextField(
                current.body,
                { note = current.copy(body = it) },
                label = { Text("Markdown") },
                textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 13.sp, color = AgentColors.TextHigh),
                modifier = Modifier.fillMaxWidth().heightIn(min = 430.dp),
            )
            if (saved.visible) Text("Saved.", color = MaterialTheme.colorScheme.primary, fontSize = 13.sp)
            ErrorText(saveError)
        }
    }
}
