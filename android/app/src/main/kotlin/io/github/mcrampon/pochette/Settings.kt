package io.github.mcrampon.pochette

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import io.github.mcrampon.pochette.core.LibraryView
import io.github.mcrampon.pochette.core.Quality
import io.github.mcrampon.pochette.core.Sort

/** What the user chose, kept on the phone. */
class Settings(context: Context) {
    private val prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    /** The best quality to stream in: Qobuz sends the best the track and the plan allow, up to it. */
    var quality: Quality
        get() = prefs.getString(QUALITY, null)?.let { saved -> Quality.entries.find { it.name == saved } } ?: Quality.HI_RES192
        set(value) = prefs.edit { putString(QUALITY, value.name) }

    /** Whether albums play at the same loudness, each turned up or down as a whole. */
    var normalize: Boolean
        get() = prefs.getBoolean(NORMALIZE, true)
        set(value) = prefs.edit { putBoolean(NORMALIZE, value) }

    /** The genres Discover shows, by Qobuz id: all when none. */
    var discoverGenres: List<ULong>
        get() = prefs.getString(DISCOVER_GENRES, null).orEmpty().split(',').mapNotNull { it.toULongOrNull() }
        set(value) = prefs.edit { putString(DISCOVER_GENRES, value.joinToString(",")) }

    /** Whether to sync with the paired devices while the app is closed, from time to time. */
    var syncInBackground: Boolean
        get() = prefs.getBoolean(SYNC_IN_BACKGROUND, true)
        set(value) = prefs.edit { putBoolean(SYNC_IN_BACKGROUND, value) }

    /** The language picked, by BCP 47 tag, none for the phone's: kept here before Android 13 only, which keeps it itself. */
    var language: String?
        get() = prefs.getString(LANGUAGE, null)
        set(value) = prefs.edit { putString(LANGUAGE, value) }

    /** The best quality to download albums in, apart from streaming's: smaller files keep more albums. */
    var downloadQuality: Quality
        get() = prefs.getString(DOWNLOAD_QUALITY, null)?.let { saved -> Quality.entries.find { it.name == saved } } ?: Quality.CD
        set(value) = prefs.edit { putString(DOWNLOAD_QUALITY, value.name) }

    /** Whether albums download on mobile data too, not only on Wi-Fi. */
    var downloadOnMobileData: Boolean
        get() = prefs.getBoolean(DOWNLOAD_ON_MOBILE_DATA, false)
        set(value) = prefs.edit { putBoolean(DOWNLOAD_ON_MOBILE_DATA, value) }

    /** The folders of the user's own music, as paths on the phone, looked in for albums. */
    var libraryFolders: List<String>
        get() = prefs.getString(LIBRARY_FOLDERS, null).orEmpty().split('\n').filter { it.isNotEmpty() }
        set(value) = prefs.edit { putString(LIBRARY_FOLDERS, value.joinToString("\n")) }

    /** Whether the user went offline, to the downloads: the app opens so until they go online. */
    var offline: Boolean
        get() = prefs.getBoolean(OFFLINE, false)
        set(value) = prefs.edit { putBoolean(OFFLINE, value) }

    /** How the library sorts and which albums it shows: the search isn't kept. */
    var libraryView: LibraryView
        get() =
            LibraryView(
                query = "",
                genres = prefs.getStringSet(LIBRARY_GENRES, null).orEmpty().sorted(),
                decades = prefs.getString(LIBRARY_DECADES, null).orEmpty().split(',').mapNotNull { it.toUShortOrNull() },
                sort = prefs.getString(LIBRARY_SORT, null)?.let { saved -> Sort.entries.find { it.name == saved } } ?: Sort.DATE_ADDED,
                reversed = prefs.getBoolean(LIBRARY_REVERSED, false),
                downloadedOnly = prefs.getBoolean(LIBRARY_DOWNLOADED_ONLY, false),
                localOnly = prefs.getBoolean(LIBRARY_LOCAL_ONLY, false),
            )
        set(value) =
            prefs.edit {
                putStringSet(LIBRARY_GENRES, value.genres.toSet())
                putString(LIBRARY_DECADES, value.decades.joinToString(","))
                putString(LIBRARY_SORT, value.sort.name)
                putBoolean(LIBRARY_REVERSED, value.reversed)
                putBoolean(LIBRARY_DOWNLOADED_ONLY, value.downloadedOnly)
                putBoolean(LIBRARY_LOCAL_ONLY, value.localOnly)
            }

    /** Call `action` when the quality changes: keep what this returns for as long as it should be called. */
    fun onQualityChanged(action: () -> Unit): SharedPreferences.OnSharedPreferenceChangeListener =
        SharedPreferences.OnSharedPreferenceChangeListener { _, key -> if (key == QUALITY) action() }
            .also(prefs::registerOnSharedPreferenceChangeListener)

    /** Call `action` when normalizing is turned on or off: keep what this returns for as long as it should be called. */
    fun onNormalizeChanged(action: () -> Unit): SharedPreferences.OnSharedPreferenceChangeListener =
        SharedPreferences.OnSharedPreferenceChangeListener { _, key -> if (key == NORMALIZE) action() }
            .also(prefs::registerOnSharedPreferenceChangeListener)

    private companion object {
        const val QUALITY = "quality"
        const val NORMALIZE = "normalize"
        const val DISCOVER_GENRES = "discover_genres"
        const val SYNC_IN_BACKGROUND = "sync_in_background"
        const val LANGUAGE = "language"
        const val LIBRARY_GENRES = "library_genres"
        const val LIBRARY_DECADES = "library_decades"
        const val LIBRARY_SORT = "library_sort"
        const val LIBRARY_REVERSED = "library_reversed"
        const val LIBRARY_DOWNLOADED_ONLY = "library_downloaded_only"
        const val LIBRARY_LOCAL_ONLY = "library_local_only"
        const val LIBRARY_FOLDERS = "library_folders"
        const val DOWNLOAD_QUALITY = "download_quality"
        const val DOWNLOAD_ON_MOBILE_DATA = "download_on_mobile_data"
        const val OFFLINE = "offline"
    }
}
