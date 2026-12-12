package com.drawk.tjapocket.native

import android.content.SharedPreferences
import org.junit.Assert.assertEquals
import org.junit.Test

/** The profile slots round-trip through SharedPreferences, including an empty title. */
class NativeProfileStorageTest {
    @Test fun emptyTitleIsSavedAndLoadedAsEmpty() {
        val prefs = InMemorySharedPreferences()
        val defaults = listOf("初心者", "", "プレイヤー")
        NativePlayerPreferences.storeProfile(prefs, listOf("", "初段", "プレイヤー1"))
        val loaded = NativePlayerPreferences.profileOf(prefs, defaults)
        assertEquals("", loaded[0])
        assertEquals("初段", loaded[1])
        assertEquals("プレイヤー1", loaded[2])
        // Saving an empty title again must not fall back to the default.
        NativePlayerPreferences.storeProfile(prefs, listOf("", "", "プレイヤー1"))
        assertEquals("", NativePlayerPreferences.profileOf(prefs, defaults)[0])
    }
}

private class InMemorySharedPreferences : SharedPreferences {
    private val values = mutableMapOf<String, Any?>()

    override fun getAll(): MutableMap<String, *> = values
    override fun getString(key: String, defValue: String?): String? = values[key] as String? ?: defValue
    override fun getStringSet(key: String, defValues: MutableSet<String>?): MutableSet<String>? =
        @Suppress("UNCHECKED_CAST") (values[key] as MutableSet<String>?) ?: defValues
    override fun getInt(key: String, defValue: Int): Int = values[key] as Int? ?: defValue
    override fun getLong(key: String, defValue: Long): Long = values[key] as Long? ?: defValue
    override fun getFloat(key: String, defValue: Float): Float = values[key] as Float? ?: defValue
    override fun getBoolean(key: String, defValue: Boolean): Boolean = values[key] as Boolean? ?: defValue
    override fun contains(key: String): Boolean = values.containsKey(key)
    override fun edit(): SharedPreferences.Editor = Editor()
    override fun registerOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit

    private inner class Editor : SharedPreferences.Editor {
        private val pending = mutableMapOf<String, Any?>()
        private var clear = false
        override fun putString(key: String, value: String?): SharedPreferences.Editor = apply { pending[key] = value }
        override fun putStringSet(key: String, values: MutableSet<String>?): SharedPreferences.Editor = apply { pending[key] = values }
        override fun putInt(key: String, value: Int): SharedPreferences.Editor = apply { pending[key] = value }
        override fun putLong(key: String, value: Long): SharedPreferences.Editor = apply { pending[key] = value }
        override fun putFloat(key: String, value: Float): SharedPreferences.Editor = apply { pending[key] = value }
        override fun putBoolean(key: String, value: Boolean): SharedPreferences.Editor = apply { pending[key] = value }
        override fun remove(key: String): SharedPreferences.Editor = apply { pending[key] = Removed }
        override fun clear(): SharedPreferences.Editor = apply { clear = true }
        override fun commit(): Boolean = applyPending()
        override fun apply() { applyPending() }
        private fun applyPending(): Boolean {
            if (clear) values.clear()
            for ((key, value) in pending) {
                if (value === Removed) values.remove(key) else values[key] = value
            }
            pending.clear()
            return true
        }
    }

    private companion object {
        val Removed = Any()
    }
}
