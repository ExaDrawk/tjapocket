package com.drawk.tjapocket.native

import java.io.File

/**
 * Whether a resumed [NativeSelectActivity] must rebuild its native session.
 *
 * The skin is compared by its effective directory, not by
 * [NativeSkin.selectedId]: a debug capture launches the activity with a skin
 * path that is deliberately not the stored selection, and the old id
 * comparison recreated the session (and lost the dan list/confirm) on every
 * return from Settings or a result.
 */
internal fun selectSessionNeedsReload(
    hasSession: Boolean,
    loading: Boolean,
    contentChanged: Boolean,
    sessionSkinPath: String?,
    currentSkinPath: String?,
): Boolean {
    if (!hasSession || loading) return false
    if (contentChanged) return true
    return sessionSkinPath != null &&
        currentSkinPath != null &&
        !sameSelectPath(sessionSkinPath, currentSkinPath)
}

/** The same skin directory, whether or not one path is canonicalized already. */
internal fun sameSelectPath(a: String, b: String): Boolean {
    val left = runCatching { File(a).canonicalPath }.getOrElse { File(a).absolutePath }
    val right = runCatching { File(b).canonicalPath }.getOrElse { File(b).absolutePath }
    return left == right
}
