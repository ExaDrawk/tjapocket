package com.drawk.tjapocket.ui

import android.content.Context
import android.graphics.Typeface

/** The bundled M PLUS Rounded 1c faces that ship with OpenTaiko skins;
 *  every skin-surface text uses them so the app never falls back to the
 *  system font mid-screen. Null (unit tests / load failure) = keep default. */
object SkinFonts {
    @Volatile private var cached: Typeface? = null

    fun regular(context: Context?): Typeface? = face(context, "MPLUSRounded1c-Regular.ttf")

    fun medium(context: Context?): Typeface? = face(context, "MPLUSRounded1c-Medium.ttf")

    private fun face(context: Context?, asset: String): Typeface? {
        cached?.let { return it }
        val app = context?.applicationContext ?: return null
        return runCatching { Typeface.createFromAsset(app.assets, "fonts/$asset") }.getOrNull()?.also { cached = it }
    }
}
