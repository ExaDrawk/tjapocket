package com.drawk.tjapocket.native

/**
 * The chart path of a dan that DANBUILDER built: no file exists for it. The native side takes the built song from the
 * hand-over when the chart bytes are empty (`tja_core::dan_builder::SENTINEL_PATH`, the same string).
 */
const val DAN_BUILDER_CHART_PATH = "::dan_builder::"

/**
 * Whether a finished play of [chartPath] enters the saves. `DBSaves.RegisterPlay` returns early for a DANBUILDER chart,
 * which has no unique ID (DBSaves.cs:458-459), so no best play, dan record or recently-played entry is kept for it.
 */
fun recordsChart(chartPath: String): Boolean = chartPath != DAN_BUILDER_CHART_PATH
