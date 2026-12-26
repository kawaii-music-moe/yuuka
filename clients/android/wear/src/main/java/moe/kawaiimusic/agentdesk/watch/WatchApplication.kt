package moe.kawaiimusic.agentdesk.watch

import android.app.Activity
import android.app.Application
import android.os.Bundle

class WatchApplication : Application() {
    private var started = 0

    override fun onCreate() {
        super.onCreate()
        WatchSettings.load(this)
        WatchNotifications.ensureChannels(this)
        // 画面が見えているか（返事を通知でも知らせるか、読み上げのあと続けて聞き取るかの判断）。
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) {
                if (activity is MainActivity) WatchBus.uiVisible = ++started > 0
            }

            override fun onActivityStopped(activity: Activity) {
                if (activity is MainActivity) WatchBus.uiVisible = --started > 0
            }

            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityResumed(activity: Activity) {}
            override fun onActivityPaused(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {}
        })
    }
}
