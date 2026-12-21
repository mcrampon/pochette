package io.github.mcrampon.pochette

import android.app.Application
import android.util.Log
import androidx.annotation.StringRes
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.mcrampon.pochette.core.Account
import io.github.mcrampon.pochette.core.AlbumCard
import io.github.mcrampon.pochette.core.AlbumPage
import io.github.mcrampon.pochette.core.LinkedTrack
import io.github.mcrampon.pochette.core.QobuzLink
import io.github.mcrampon.pochette.core.ArtistCard
import io.github.mcrampon.pochette.core.ArtistPage
import io.github.mcrampon.pochette.core.Discover
import io.github.mcrampon.pochette.core.Genre
import io.github.mcrampon.pochette.core.LibraryView
import io.github.mcrampon.pochette.core.LocalObserver
import io.github.mcrampon.pochette.core.isLocalAlbum
import io.github.mcrampon.pochette.core.Lyrics
import io.github.mcrampon.pochette.core.Period
import io.github.mcrampon.pochette.core.Plays
import io.github.mcrampon.pochette.core.PochetteException
import io.github.mcrampon.pochette.core.Quality
import io.github.mcrampon.pochette.core.Sort
import io.github.mcrampon.pochette.core.Stats
import io.github.mcrampon.pochette.playback.NowPlaying
import io.github.mcrampon.pochette.playback.Playback
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.work.WorkInfo
import androidx.work.WorkManager
import kotlin.random.Random

/** Where the app is: signing in, or in the user's library. */
sealed interface Stage {
    data object Starting : Stage

    /** Not signed in: `url` while the sign-in page is open, `error` if the last try failed. */
    data class SignedOut(val url: String? = null, val error: String? = null) : Stage

    /** The kept session couldn't be checked, as without a network: the user may go offline, with albums downloaded. */
    data class Unreachable(val error: String, val canGoOffline: Boolean) : Stage

    /** Offline, as the user chose, with albums downloaded: they're what shows, until the user goes online. */
    data object Offline : Stage

    data class SignedIn(val account: Account) : Stage
}

/** The albums downloaded, and those downloading, with how far: none while waiting, as for Wi-Fi. */
data class Downloads(val done: Set<String> = emptySet(), val going: Map<String, Float?> = emptyMap())

/**
 * The user's albums, as the library shows them: `any` when there are some, shown or not, `hasLocal` when some are from
 * their own files, here or on their other devices, `hasHere` when some of those are on the phone.
 */
data class Library(
    val albums: List<AlbumCard> = emptyList(),
    val any: Boolean = false,
    val hasLocal: Boolean = false,
    val hasHere: Boolean = false,
    val refreshing: Boolean = false,
    val error: String? = null,
)

/** Something loaded from Qobuz, as a screen shows it. */
sealed interface Load<out T> {
    data object Pending : Load<Nothing>

    data class Done<T>(val value: T) : Load<T>

    data class Failed(val error: String) : Load<Nothing>
}

/** Search results: the artists, and the albums a page at a time. */
data class Found(val query: String, val artists: Load<List<ArtistCard>>, val albums: Paged)

/** The stats of `period`, and the periods with plays to pick from: the years, latest first, and the months of the year shown. */
data class StatsPage(val period: Period, val years: List<Int>, val months: List<Int>, val stats: Stats)

/** How many artists a search shows, as on desktop. */
private const val ARTISTS_FOUND = 12u

/** What the screens show, and what they ask of the core. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class AppModel(app: Application) : AndroidViewModel(app) {
    private val core = (app as PochetteApp).core
    private val sessions = SessionStore(app)
    val settings = Settings(app)

    private val _stage = MutableStateFlow<Stage>(Stage.Starting)
    val stage: StateFlow<Stage> = _stage.asStateFlow()

    private val _library = MutableStateFlow(Library())
    val library: StateFlow<Library> = _library.asStateFlow()

    val playback = Playback(app)

    /** Something that went wrong, to show once. */
    private val _notice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = _notice.asStateFlow()

    val navigation = Navigation()

    /** Album pages already loaded, as going back to one is common. */
    private val pages = HashMap<String, AlbumPage>()
    private val artists = HashMap<ULong, ArtistPage>()

    /** Lyrics already found, by track. */
    private val lyrics = HashMap<ULong, Lyrics>()

    /** Long lists, by the key of their screen: they stay as scrolled while it's open. */
    private val lists = HashMap<String, Paged>()

    /** Discover, for the genres picked. */
    var discover by mutableStateOf<Load<Discover>>(Load.Pending)
        private set
    private var genres: List<Genre>? = null

    var found by mutableStateOf<Found?>(null)
        private set
    private var searching: Job? = null

    /** Show the library's albums as `view` says, keeping its sort and filters for next time. */
    fun show(view: LibraryView) {
        this.view = view
        settings.libraryView = view
        filtering?.cancel()
        filtering = viewModelScope.launch { reshow() }
    }

    /** The genres and decades of the albums the library shows, to filter them by. */
    fun libraryGenres(): List<String> = core.libraryGenres(shown().downloadedOnly)

    fun libraryDecades(): List<UShort> = core.libraryDecades(shown().downloadedOnly)

    /** The view of the library: offline, of the albums downloaded. */
    private fun shown(): LibraryView = if (offline) view.copy(downloadedOnly = true) else view

    val offline: Boolean get() = _stage.value is Stage.Offline

    private val _downloads = MutableStateFlow(Downloads(core.downloadedIds().toSet()))
    val downloads: StateFlow<Downloads> = _downloads.asStateFlow()

    /** Download `album`, to listen to offline. */
    fun download(album: AlbumCard) = DownloadWorker.start(getApplication(), album.id, album.title, settings.downloadOnMobileData)

    /** Fetch `page`'s album from the device it's on, into the library folder `folder`. */
    fun fetch(page: AlbumPage, folder: String) {
        val device = page.deviceId ?: return
        DownloadWorker.fetch(getApplication(), page.card.id, page.card.title, device, folder)
    }

    /** Stop downloading album `id`, and remove what's there of it. */
    fun cancelDownload(id: String) {
        DownloadWorker.cancel(getApplication(), id)
        if (core.isRemoteAlbum(id)) {
            core.discardFetch(id, libraryFolders)
            return
        }
        removeDownload(id)
    }

    /** Whether album `id` is on another device, and not here: it plays once fetched. */
    fun isRemote(id: String): Boolean = core.isRemoteAlbum(id)

    /** Whether album `id` came from another device, and is here: its copy can be removed. */
    fun isReceived(id: String): Boolean = core.isReceivedAlbum(id)

    /** Remove album `id`, which came from another device, from the phone. */
    fun removeReceived(id: String) {
        try {
            core.removeReceivedAlbum(id, libraryFolders)
        } catch (err: PochetteException) {
            _notice.value = err.message
        }
    }

    /** Goes up each time the local albums change, or those of the other devices: an album fetched is here. */
    private val _localVersion = MutableStateFlow(0)
    val localVersion: StateFlow<Int> = _localVersion.asStateFlow()

    fun removeDownload(id: String) {
        try {
            core.removeDownload(id)
        } catch (err: PochetteException) {
            _notice.value = err.message
        }
        downloadsChanged()
    }

    fun removeAllDownloads() {
        DownloadWorker.cancelAll(getApplication())
        try {
            core.removeAllDownloads()
        } catch (err: PochetteException) {
            _notice.value = err.message
        }
        downloadsChanged()
    }

    /** How much room the downloads take, in bytes. */
    fun downloadsSize(): Long = core.downloadsSize().toLong()

    var downloadQuality: Quality
        get() = settings.downloadQuality
        set(value) {
            settings.downloadQuality = value
        }

    /** Whether albums download on mobile data too: those waiting for Wi-Fi go on at once when it's allowed. */
    var downloadOnMobileData: Boolean
        get() = settings.downloadOnMobileData
        set(value) {
            settings.downloadOnMobileData = value
            for ((id, _) in _downloads.value.going) {
                val title = card(id)?.title ?: pages[id]?.card?.title ?: continue
                DownloadWorker.start(getApplication(), id, title, value)
            }
        }

    private fun downloadsChanged() {
        _downloads.value = _downloads.value.copy(done = core.downloadedIds().toSet())
        pages.clear()
        // Offline with none left, there's nothing to show: online again.
        if (offline && !anyOffline()) {
            settings.offline = false
            _stage.value = Stage.Starting
            return resume()
        }
        if (shown().downloadedOnly) viewModelScope.launch { reshow() }
    }

    /** Follow the downloads, as WorkManager runs them: how far each goes, and those that end. */
    private suspend fun followDownloads() {
        // What's already over when the app opens isn't news.
        val seen = HashMap<java.util.UUID, WorkInfo.State>()
        var first = true
        WorkManager.getInstance(getApplication()).getWorkInfosByTagFlow(DownloadWorker.WORK_TAG).collect { works ->
            val going = HashMap<String, Float?>()
            var ended = false
            for (work in works) {
                val id = DownloadWorker.albumOf(work) ?: continue
                when (work.state) {
                    WorkInfo.State.RUNNING -> going[id] = work.progress.getFloat(DownloadWorker.PROGRESS, 0f)
                    WorkInfo.State.ENQUEUED, WorkInfo.State.BLOCKED -> going[id] = null
                    else -> {}
                }
                val before = seen.put(work.id, work.state)
                if (!first && before != work.state && work.state.isFinished) {
                    ended = true
                    if (work.state == WorkInfo.State.FAILED) {
                        val title = work.outputData.getString(DownloadWorker.TITLE).orEmpty()
                        val error = work.outputData.getString(DownloadWorker.ERROR).orEmpty()
                        _notice.value = text(R.string.cant_download, title, error)
                    }
                }
            }
            first = false
            _downloads.value = _downloads.value.copy(going = going)
            if (ended) downloadsChanged()
        }
    }

    /** Show the downloads only, without asking Qobuz anything, until the user goes online: kept for next time. */
    fun goOffline() {
        if (!anyOffline()) return
        settings.offline = true
        // The pages opened in the other tabs need Qobuz.
        navigation.reset()
        _stage.value = Stage.Offline
        viewModelScope.launch { reshow() }
    }

    /** Back to Qobuz, from offline: the downloads stay in sight while it's asked, and if it can't be reached. */
    fun goOnline() {
        if (offline && !_library.value.refreshing) resume()
    }

    /** Play one of the albums shown, picked at random: another than the one playing, when there's another. */
    fun playRandom() {
        // Not those on other devices, which play once fetched.
        val albums = _library.value.albums.filter { !core.isRemoteAlbum(it.id) }
        if (albums.isEmpty()) return
        var index = Random.nextInt(albums.size)
        if (albums.size > 1 && albums[index].id == playback.now.value?.albumId) index = (index + 1) % albums.size
        val card = albums[index]
        viewModelScope.launch {
            try {
                playback.play(album(card.id))
            } catch (expired: PochetteException.SignedOut) {
                return@launch
            } catch (err: PochetteException) {
                _notice.value = text(R.string.cant_play_album, card.title, err.message.orEmpty())
            }
        }
    }

    /** The stats period picked, none for the latest year. */
    var statsPeriod by mutableStateOf<Period?>(null)

    /** Which albums the library shows, and in what order. */
    var view by mutableStateOf(settings.libraryView)
        private set
    private var filtering: Job? = null
    private var signingIn: Job? = null

    val sync = (app as PochetteApp).sync

    init {
        core.observeLocal(
            object : LocalObserver {
                override fun localChanged() {
                    viewModelScope.launch { onLocalChanged() }
                }
            },
        )
        core.setLocalFolders(settings.libraryFolders)
        // Offline as the user left it, with the downloads or their own files, if they're still there: the
        // folders are only being read.
        if (settings.offline && sessions.load() != null && (_downloads.value.done.isNotEmpty() || settings.libraryFolders.isNotEmpty())) {
            _stage.value = Stage.Offline
            viewModelScope.launch { reshow() }
        } else {
            settings.offline = false
            resume()
        }
        viewModelScope.launch { followDownloads() }
        // Sorted by plays, the albums move as plays come, here or from another device.
        viewModelScope.launch {
            sync.plays.drop(1).collect {
                if (_stage.value is Stage.SignedIn && view.sort in listOf(Sort.LAST_PLAYED, Sort.PLAY_COUNT)) reshow()
            }
        }
    }

    /** The folders of the user's own music, as paths on the phone: their albums show among the others. */
    var libraryFolders by mutableStateOf(settings.libraryFolders)
        private set

    /** Look for albums in `folder` too, a path on the phone. */
    fun addLibraryFolder(folder: String) {
        if (folder in libraryFolders) return
        changeLibraryFolders(libraryFolders + folder)
    }

    fun removeLibraryFolder(folder: String) = changeLibraryFolders(libraryFolders - folder)

    private fun changeLibraryFolders(folders: List<String>) {
        libraryFolders = folders
        settings.libraryFolders = folders
        core.setLocalFolders(folders)
    }

    /** Look at the folders again, as when the app comes back: what changed meanwhile may have gone unseen. */
    fun rescanLocal() = core.rescanLocal()

    /** Whether there's something to listen to offline: albums downloaded, or the user's own. */
    private fun anyOffline(): Boolean = _downloads.value.done.isNotEmpty() || core.hasLocalAlbums()

    /** The albums in the user's own files changed: show them as they are, their pages too. */
    private suspend fun onLocalChanged() {
        pages.keys.removeAll { isLocalAlbum(it) }
        _localVersion.value++
        reshow()
    }

    /** Pair with a device nearby, by its id, or at an address. */
    fun pair(target: String) = core.pair(target)

    /** Whether the user saw the same code on both devices. */
    fun answerPairing(accept: Boolean) = core.answerPairing(accept)

    fun dismissPairing() = core.dismissPairing()

    /** Stop syncing with a device. */
    fun forget(id: String) = core.forget(id)

    /** Be ready to pair, as while the settings show. */
    fun setPairable(pairable: Boolean) = core.setPairable(pairable)

    /** Whether albums play at the same loudness: the player follows it, the album playing too. */
    var normalize: Boolean
        get() = settings.normalize
        set(value) {
            settings.normalize = value
        }

    var syncInBackground: Boolean
        get() = settings.syncInBackground
        set(value) {
            settings.syncInBackground = value
            SyncWorker.schedule(getApplication(), value)
        }

    /** Sign in with the session kept from before, if there's one. */
    fun resume() {
        val kept = sessions.load()
        if (kept == null) {
            _stage.value = Stage.SignedOut()
            return
        }
        // Offline, the downloads stay in sight while Qobuz is asked, with the spinner of a refresh.
        if (offline) {
            _library.value = _library.value.copy(refreshing = true)
        } else {
            _stage.value = Stage.Starting
        }
        viewModelScope.launch {
            try {
                val account = core.restore(kept)
                settings.offline = false
                // The spinner from offline: the refresh that follows shows its own.
                _library.value = _library.value.copy(refreshing = false)
                signedIn(account)
            } catch (expired: PochetteException.SignedOut) {
                settings.offline = false
                sessions.clear()
                _stage.value = Stage.SignedOut(error = text(R.string.sign_in_again, expired.message.orEmpty()))
            } catch (err: PochetteException) {
                if (offline) {
                    _library.value = _library.value.copy(refreshing = false)
                    _notice.value = err.message
                } else {
                    // The user decides whether to go offline.
                    _stage.value = Stage.Unreachable(err.message.orEmpty(), canGoOffline = anyOffline())
                }
            }
        }
    }

    /** Open Qobuz's sign-in page with `open`, and wait for the user to sign in there. */
    fun signIn(open: (String) -> Unit) {
        signingIn?.cancel()
        signingIn =
            viewModelScope.launch {
                try {
                    val signIn = core.beginSignIn(signedIn(getApplication<Application>()))
                    _stage.value = Stage.SignedOut(url = signIn.url())
                    open(signIn.url())
                    signIn.redirected()
                    // Android keeps apps in the background off the network: the screen
                    // brings the app back, if the browser didn't, before Qobuz is asked.
                    _stage.value = Stage.Starting
                    signedIn(signIn.finish())
                } catch (err: PochetteException) {
                    _stage.value = Stage.SignedOut(error = err.message)
                }
            }
    }

    fun cancelSignIn() {
        signingIn?.cancel()
        _stage.value = Stage.SignedOut()
    }

    fun open(screen: Screen) = navigation.open(screen)

    /** The album's page, from Qobuz the first time. */
    suspend fun album(id: String): AlbumPage = pages[id] ?: ask { core.album(id) }.also { pages[id] = it }

    suspend fun artist(id: ULong): ArtistPage = artists[id] ?: ask { core.artist(id) }.also { artists[id] = it }

    /** A track, from a link, with the album it's on. */
    suspend fun track(id: ULong): LinkedTrack = ask { core.track(id) }

    /** A Qobuz link opened before signing in, to open once signed in. */
    private var pendingLink: QobuzLink? = null

    /** Open what a Qobuz link points to, now or once signed in. */
    fun openLink(link: QobuzLink) {
        if (_stage.value is Stage.SignedIn) open(screenOf(link)) else pendingLink = link
    }

    private fun screenOf(link: QobuzLink): Screen =
        when (link) {
            is QobuzLink.Album -> Screen.Album(link.id)
            // The page shows the name once loaded.
            is QobuzLink.Artist -> Screen.Artist(link.id, "")
            is QobuzLink.Track -> Screen.Track(link.id)
        }

    /** The lyrics of the track playing, from LRCLIB the first time. */
    suspend fun lyrics(now: NowPlaying): Lyrics {
        val trackId = now.trackId ?: return Lyrics.Missing
        return lyrics[trackId] ?: core.lyrics(now.albumId, trackId).also { lyrics[trackId] = it }
    }

    /** An album the library knows, to show before its page loads. */
    fun card(id: String): AlbumCard? = _library.value.albums.find { it.id == id }

    /** How often the album was played, on every device: it changes as tracks are heard. */
    fun plays(id: String): Plays = core.albumPlays(id)

    fun isFavorite(id: String): Boolean = core.isFavorite(id)

    /** Add the album to the favorites, or take it out: `failed` if Qobuz refused. */
    fun setFavorite(album: AlbumCard, favorite: Boolean, failed: () -> Unit) {
        viewModelScope.launch {
            try {
                core.setFavorite(album.id, favorite)
                reshow()
            } catch (err: PochetteException) {
                failed()
                _notice.value = text(if (favorite) R.string.cant_add_favorite else R.string.cant_remove_favorite, album.title, err.message.orEmpty())
            }
        }
    }

    /** The albums of a screen's long list, loading the first page the first time. */
    fun list(screen: Screen): Paged =
        lists.getOrPut(screen.key) {
            val fetch: suspend (UInt) -> io.github.mcrampon.pochette.core.AlbumList =
                when (screen) {
                    is Screen.Section -> { offset -> core.discoverSection(screen.section, screen.genres, offset, PAGE_SIZE) }
                    is Screen.Releases -> { offset -> core.artistReleases(screen.artistId, screen.kind, offset, PAGE_SIZE) }
                    else -> error("${screen.key} has no list")
                }
            Paged(viewModelScope) { offset -> ask { fetch(offset) } }.also { it.more() }
        }

    /** Load Discover again, for the genres picked: after picking others, or failing. */
    fun loadDiscover() {
        discover = Load.Pending
        val picked = settings.discoverGenres
        viewModelScope.launch {
            discover =
                try {
                    Load.Done(ask { core.discover(picked) })
                } catch (err: PochetteException) {
                    Load.Failed(err.message.orEmpty())
                }
        }
    }

    /** The genres Discover can show, from Qobuz the first time. */
    suspend fun genres(): List<Genre> = genres ?: ask { core.genres() }.also { genres = it }

    fun pickGenres(picked: List<ULong>) {
        settings.discoverGenres = picked
        loadDiscover()
    }

    /** Search Qobuz for `query`: artists, and albums a page at a time. */
    fun search(query: String) {
        val trimmed = query.trim()
        if (trimmed == found?.query) return
        searching?.cancel()
        if (trimmed.isEmpty()) {
            found = null
            return
        }
        val albums = Paged(viewModelScope) { offset -> ask { core.searchAlbums(trimmed, offset, PAGE_SIZE) } }
        found = Found(trimmed, Load.Pending, albums)
        albums.more()
        searching =
            viewModelScope.launch {
                val artists =
                    try {
                        Load.Done(ask { core.searchArtists(trimmed, ARTISTS_FOUND) })
                    } catch (err: PochetteException) {
                        Load.Failed(err.message.orEmpty())
                    }
                found = found?.takeIf { it.query == trimmed }?.copy(artists = artists)
            }
    }

    /** Close the screen on top, forgetting what it loaded. Returns the key of its state. */
    fun back(): String? {
        val closing = navigation.top
        val key = navigation.back() ?: return null
        if (navigation.screens.none { it.key == closing.key }) lists.remove(closing.key)
        return key
    }

    /**
     * The stats of the period picked, with the plays the logs hold now; none before anything was played. A period
     * that no longer has plays, as syncing may remove some, gives way to its year or the latest year.
     */
    suspend fun stats(): StatsPage? =
        withContext(Dispatchers.IO) {
            val years = core.statsYears()
            val latest = years.firstOrNull() ?: return@withContext null
            val period =
                when (val picked = statsPeriod) {
                    null -> Period.Year(latest)
                    Period.All -> picked
                    is Period.Year -> if (picked.year in years) picked else Period.Year(latest)
                    is Period.Month ->
                        when {
                            picked.year !in years -> Period.Year(latest)
                            picked.month !in core.statsMonths(picked.year) -> Period.Year(picked.year)
                            else -> picked
                        }
                }
            val months =
                when (period) {
                    Period.All -> emptyList()
                    is Period.Year -> core.statsMonths(period.year)
                    is Period.Month -> core.statsMonths(period.year)
                }
            StatsPage(period, years, months, core.stats(period))
        }

    fun noticeShown() {
        _notice.value = null
    }

    override fun onCleared() {
        playback.release()
    }

    fun signOut() {
        settings.offline = false
        playback.stop()
        core.signOut()
        pages.clear()
        artists.clear()
        lists.clear()
        discover = Load.Pending
        found = null
        statsPeriod = null
        navigation.reset()
        sessions.clear()
        _library.value = Library()
        _stage.value = Stage.SignedOut()
    }

    /** Get the user's albums from Qobuz again. */
    fun refresh() {
        // Offline, there's nothing to ask Qobuz until the user goes online.
        if (offline) return
        if (_library.value.refreshing) return
        _library.value = _library.value.copy(refreshing = true, error = null)
        viewModelScope.launch {
            val error =
                try {
                    ask { core.refreshLibrary() }
                    null
                } catch (expired: PochetteException.SignedOut) {
                    return@launch
                } catch (err: PochetteException) {
                    err.message
                }
            _library.value = _library.value.copy(refreshing = false, error = error)
            reshow()
        }
    }

    /** A text of the app, in the language it shows. */
    private fun text(@StringRes id: Int, vararg args: Any): String = Language.wrap(getApplication()).getString(id, *args)

    /** Ask Qobuz, signing out if it no longer takes the session. */
    private suspend fun <T> ask(call: suspend () -> T): T =
        try {
            call()
        } catch (expired: PochetteException.SignedOut) {
            if (_stage.value is Stage.SignedIn) signOut()
            throw expired
        }

    private suspend fun signedIn(account: Account) {
        core.session()?.let(sessions::save)
        _stage.value = Stage.SignedIn(account)
        pendingLink?.let {
            pendingLink = null
            open(screenOf(it))
        }
        takeUpListening()
        refresh()
    }

    /** Get the album that was playing when the app last went ready to play again, paused where it was. */
    private fun takeUpListening() {
        val point = core.resumePoint() ?: return
        viewModelScope.launch {
            val page =
                try {
                    album(point.albumId)
                } catch (err: PochetteException) {
                    Log.w("Pochette", "Can't load album ${point.albumId} to take up the listening: ${err.message}")
                    return@launch
                }
            playback.cue(page, point.trackId, point.positionMs.toLong())
        }
    }

    /** Show the albums the view picks. */
    private suspend fun reshow() {
        val view = shown()
        val (albums, any) =
            withContext(Dispatchers.Default) {
                val albums = core.library(view)
                // Whether none match, or there's none at all.
                albums to (albums.isNotEmpty() || core.library(LibraryView("", emptyList(), emptyList(), Sort.DATE_ADDED, false, view.downloadedOnly, false)).isNotEmpty())
            }
        val hasHere = core.hasLocalAlbums()
        // Offline, those on other devices don't show.
        val hasLocal = hasHere || (!view.downloadedOnly && core.hasRemoteAlbums())
        _library.value = _library.value.copy(albums = albums, any = any, hasLocal = hasLocal, hasHere = hasHere)
        // Only the local albums, once there are none, would show nothing.
        if (!hasLocal && this.view.localOnly) show(this.view.copy(localOnly = false))
    }

    companion object {
        /**
         * Opens the app: the browser goes there once signed in. Its scheme is the app's id, which a
         * test build has its own of. See the manifest.
         */
        fun signedIn(context: android.content.Context) = "${context.packageName}://signed-in"
    }
}
