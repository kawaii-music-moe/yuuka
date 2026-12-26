package moe.kawaiimusic.agentdesk

import android.app.Activity
import android.app.Application
import android.os.Bundle
import coil.ImageLoader
import coil.ImageLoaderFactory
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.device.AppVisibility
import moe.kawaiimusic.agentdesk.device.PushRegistration
import moe.kawaiimusic.agentdesk.wear.WatchLink

class AgentDeskApplication : Application(), ImageLoaderFactory {
    lateinit var container: AppContainer
        private set

    override fun onCreate() {
        super.onCreate()
        container = AppContainer(this)
        AppNotifications.ensureChannels(this)
        // FCM で起こされたとき（画面が無いとき）にも受け取れるよう、覚えている設定値で Firebase を初期化する。
        PushRegistration.initFromCache(this)
        WatchLink.followAgent(this, container)
        // 返信の通知は、アプリの画面が前面にいないときだけ出す。
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) = AppVisibility.onStart()
            override fun onActivityStopped(activity: Activity) = AppVisibility.onStop()
            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityResumed(activity: Activity) {}
            override fun onActivityPaused(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {}
        })
    }

    /** チャット添付画像は認証必須の同一オリジン URL なので、Bearer を付ける OkHttp で読み込む。 */
    override fun newImageLoader(): ImageLoader = ImageLoader.Builder(this)
        .okHttpClient { container.api.http }
        .build()
}
