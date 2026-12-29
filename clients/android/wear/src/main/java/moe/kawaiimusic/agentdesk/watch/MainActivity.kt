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
 * 時計の入口。[HomeScreen] から [ChatScreen] を開いて音声で話しかける。返事は時計に表示し、
 * 「読み上げ」がオンなら（[WatchSettings.readAloud]）声でも聞ける。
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
private const val ROUTE_CHAT = "chat"

@Composable
private fun WatchApp() {
    NotificationPermission()
    val nav = rememberSwipeDismissableNavController()
    SwipeDismissableNavHost(navController = nav, startDestination = ROUTE_HOME) {
        composable(ROUTE_HOME) { HomeScreen(onTalk = { nav.navigate(ROUTE_CHAT) }) }
        composable(ROUTE_CHAT) { ChatScreen() }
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
