package moe.kawaiimusic.agentdesk.watch

import android.Manifest
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.navigation.SwipeDismissableNavHost
import androidx.wear.compose.navigation.composable
import androidx.wear.compose.navigation.rememberSwipeDismissableNavController

/**
 * 時計の入口。[HomeScreen] で 2 つのモードを選び、[ChatScreen] を開く:
 * - 話しかける（通知モード）: 音声で指示を送り、返事はスマホに通知する（スマホで読む）
 * - 会話する（会話モード）: 返事を時計に表示して読み上げ、続けて聞き取る
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                WatchApp()
            }
        }
    }
}

private const val ROUTE_HOME = "home"

@Composable
private fun WatchApp() {
    NotificationPermission()
    val nav = rememberSwipeDismissableNavController()
    SwipeDismissableNavHost(navController = nav, startDestination = ROUTE_HOME) {
        composable(ROUTE_HOME) { HomeScreen(onOpen = { nav.navigate(it.name) }) }
        ChatMode.entries.forEach { mode ->
            composable(mode.name) { ChatScreen(mode) }
        }
    }
}

/** 返事・アラームの通知に要る許可（Wear OS 4 以降）。初回だけ尋ねる。 */
@Composable
private fun NotificationPermission() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    var asked by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!WatchNotifications.hasPermission(context) && !asked) {
            asked = true
            launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}
