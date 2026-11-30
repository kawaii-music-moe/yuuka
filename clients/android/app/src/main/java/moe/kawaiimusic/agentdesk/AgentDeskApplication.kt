package moe.kawaiimusic.agentdesk

import android.app.Application
import coil.ImageLoader
import coil.ImageLoaderFactory

class AgentDeskApplication : Application(), ImageLoaderFactory {
    lateinit var container: AppContainer
        private set

    override fun onCreate() {
        super.onCreate()
        container = AppContainer(this)
    }

    /** チャット添付画像は認証必須の同一オリジン URL なので、Bearer を付ける OkHttp で読み込む。 */
    override fun newImageLoader(): ImageLoader = ImageLoader.Builder(this)
        .okHttpClient { container.api.http }
        .build()
}
