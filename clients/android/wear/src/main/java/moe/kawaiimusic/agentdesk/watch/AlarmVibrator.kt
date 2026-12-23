package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import android.media.AudioAttributes
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager

/** 鳴っているアラームの振動。 */
object AlarmVibrator {
    private const val ON_MS = 800L
    private const val OFF_MS = 600L

    /** 画面が出るまでの振動の周期数（約 84 秒）。 */
    private const val INITIAL_CYCLES = 60

    /**
     * 画面が出るまでの振動。画面が出ればそちらが [vibrateUntilCancelled] に切り替える。プロセスが止められても
     * 鳴りっぱなしにならないよう、ここでは有限にする。
     */
    fun vibrateForAWhile(context: Context) {
        vibrate(context, VibrationEffect.createWaveform(timings(INITIAL_CYCLES), -1))
    }

    /** [cancel] するまで振動を繰り返す（画面が出ている間だけ使う）。 */
    fun vibrateUntilCancelled(context: Context) {
        vibrate(context, VibrationEffect.createWaveform(timings(cycles = 1), 1))
    }

    fun cancel(context: Context) {
        vibrator(context)?.cancel()
    }

    /** 振動の長さの並び（先頭は始めるまでの待ち時間、以後は振動・休みの繰り返し）。 */
    internal fun timings(cycles: Int): LongArray =
        longArrayOf(0) + LongArray(cycles * 2) { i -> if (i % 2 == 0) ON_MS else OFF_MS }

    private fun vibrate(context: Context, effect: VibrationEffect) {
        val vibrator = vibrator(context) ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_ALARM))
        } else {
            @Suppress("DEPRECATION")
            vibrator.vibrate(effect, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build())
        }
    }

    private fun vibrator(context: Context): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        context.getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Vibrator::class.java)
    }
}
