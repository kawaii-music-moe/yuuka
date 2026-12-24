package moe.kawaiimusic.agentdesk

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences

/** 単体テスト用の Context。設定（SharedPreferences）だけをメモリに持つ（android.jar のスタブは何も覚えない）。 */
class FakeContext : ContextWrapper(null) {
    private val preferences = mutableMapOf<String, SharedPreferences>()

    override fun getApplicationContext(): Context = this

    override fun getSharedPreferences(name: String, mode: Int): SharedPreferences =
        preferences.getOrPut(name) { FakePreferences() }
}

private class FakePreferences : SharedPreferences {
    private val values = mutableMapOf<String, Any?>()

    override fun getAll(): MutableMap<String, *> = values.toMutableMap()
    override fun contains(key: String): Boolean = key in values
    override fun getString(key: String, defValue: String?): String? = get(key, defValue)
    override fun getStringSet(key: String, defValues: MutableSet<String>?): MutableSet<String>? = get(key, defValues)
    override fun getInt(key: String, defValue: Int): Int = get(key, defValue)
    override fun getLong(key: String, defValue: Long): Long = get(key, defValue)
    override fun getFloat(key: String, defValue: Float): Float = get(key, defValue)
    override fun getBoolean(key: String, defValue: Boolean): Boolean = get(key, defValue)
    override fun registerOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun edit(): SharedPreferences.Editor = MemoryEditor()

    @Suppress("UNCHECKED_CAST")
    private fun <T> get(key: String, default: T): T = if (key in values) values[key] as T else default

    /** 書いた値はすぐに反映する（`apply` を待つ使い方をしているコードは無い）。 */
    private inner class MemoryEditor : SharedPreferences.Editor {
        private fun put(key: String, value: Any?): SharedPreferences.Editor {
            values[key] = value
            return this
        }

        override fun putString(key: String, value: String?): SharedPreferences.Editor = put(key, value)
        override fun putStringSet(key: String, value: MutableSet<String>?): SharedPreferences.Editor = put(key, value)
        override fun putInt(key: String, value: Int): SharedPreferences.Editor = put(key, value)
        override fun putLong(key: String, value: Long): SharedPreferences.Editor = put(key, value)
        override fun putFloat(key: String, value: Float): SharedPreferences.Editor = put(key, value)
        override fun putBoolean(key: String, value: Boolean): SharedPreferences.Editor = put(key, value)
        override fun remove(key: String): SharedPreferences.Editor = also { values.remove(key) }
        override fun clear(): SharedPreferences.Editor = also { values.clear() }
        override fun commit(): Boolean = true
        override fun apply() = Unit
    }
}
