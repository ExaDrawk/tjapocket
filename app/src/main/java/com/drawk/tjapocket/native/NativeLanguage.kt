package com.drawk.tjapocket.native

import android.content.Context
import com.drawk.tjapocket.R
import org.json.JSONObject
import androidx.core.content.edit

internal fun supportedUiLanguage(tag: String): String = tag.substringBefore('-').substringBefore('_')
    .lowercase(java.util.Locale.ROOT).takeIf { it in listOf("ja", "en", "ko", "zh", "ru") } ?: "en"

/** One original translation catalog is shared by native UI and Rust menus. */
internal object NativeLanguage {
    private val tags=listOf("system","ja","en","ko","zh","ru")
    fun names(context: Context)=listOf(text(context,"端末の言語に合わせる"),"日本語","English","한국어","中文（简体）","Русский")
    private var catalog: JSONObject? = null
    private fun data(context: Context): JSONObject = catalog ?: context.resources.openRawResource(R.raw.ui_translations).bufferedReader().use {
        JSONObject(it.readText()).also { catalog=it }
    }
    private fun saved(context: Context) = context.getSharedPreferences("game-settings",Context.MODE_PRIVATE)
        .getString("language","system").takeIf {it in tags} ?: "system"
    fun tag(context: Context): String = saved(context).let { if (it == "system")
        supportedUiLanguage(android.content.res.Resources.getSystem().configuration.locales[0].toLanguageTag()) else it }
    fun index(context: Context) = tags.indexOf(saved(context))
    fun currentLabel(context: Context) = names(context)[index(context)]
    fun save(context: Context, index: Int) {
        require(index in tags.indices)
        context.getSharedPreferences("game-settings",Context.MODE_PRIVATE).edit { putString("language",tags[index]) }
        sync(context)
    }
    fun sync(context: Context, language: String? = null) =
        NativeBridge.nativeSetSkinLocale(language ?: tag(context))
    fun wrap(context: Context): Context {
        val configuration=android.content.res.Configuration(context.resources.configuration)
        configuration.setLocale(java.util.Locale.forLanguageTag(tag(context)))
        return context.createConfigurationContext(configuration)
    }
    fun text(context: Context, source: String): String {
        val language=tag(context)
        if(language == "ja") return source
        val data=data(context)
        data.optJSONObject(source)?.optString(language)?.takeIf {it.isNotBlank()}?.let {return it}
        for (heading in listOf("標準", "端末", "追加フォント")) {
            if(source.startsWith("$heading / ")) return text(context,heading)+source.removePrefix(heading)
        }
        if(source.endsWith(" / 標準")) return source.removeSuffix("標準")+text(context,"標準")
        Regex("(^| / )(キャラクター|プチキャラ) ([0-9]+)$").find(source)?.let { match ->
            val suffix=match.groupValues[2]+" "+match.groupValues[3]
            return source.dropLast(suffix.length)+text(context,match.groupValues[2])+" "+match.groupValues[3]
        }
        for (heading in listOf("譜面を読み込めません", "曲を追加しました", "曲を追加")) {
            if(source.startsWith("$heading:") || source.startsWith("$heading (+")) {
                return text(context,heading)+source.removePrefix(heading)
            }
        }
        // Numeric captions retain their values/units; never translate song titles.
        val prefix=source.substringBefore("  ")
        if(prefix != source) data.optJSONObject(prefix)?.optString(language)?.takeIf {it.isNotBlank()}?.let {
            return it+source.removePrefix(prefix)
        }
        return source
    }
    fun format(context: Context, source: String, vararg values: Any): String =
        String.format(java.util.Locale.forLanguageTag(tag(context)), text(context,source), *values)
    fun error(context: Context, error: Throwable): String {
        val data=data(context)
        val source=error.message?.takeIf { data.has(it) }
            ?: "操作を完了できません。アクセス権と空き容量を確認してください"
        return text(context,source)
    }
}
