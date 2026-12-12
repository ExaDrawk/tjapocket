package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import com.drawk.tjapocket.native.NativeSkin
import java.io.File
import org.json.JSONObject

class SkinResolveInstrumentation : Instrumentation() {
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); start() }
    override fun onStart() {
        val report = JSONObject()
        val result = runCatching {
            val available = NativeSkin.available(targetContext)
            val array = org.json.JSONArray()
            available.forEach { skin ->
                array.put(JSONObject().put("id", skin.id).put("label", skin.label)
                    .put("dir", skin.assets.path).put("default", skin.isDefault))
            }
            report.put("available", array)
            report.put("selectedId", NativeSkin.selectedId(targetContext))
            report.put("stored", targetContext.getSharedPreferences("skin-selection", 0).getString("selected", null))
        }
        report.put("passed", result.isSuccess)
        report.put("error", result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(targetContext.filesDir, "skin-resolve.json").writeText(report.toString(2))
        finish(if (result.isSuccess) -1 else 0, Bundle().apply { putString("stream", report.toString(2)) })
    }
}
