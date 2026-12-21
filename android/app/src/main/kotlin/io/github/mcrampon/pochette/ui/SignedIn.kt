package io.github.mcrampon.pochette.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.TextButton
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.mcrampon.pochette.AppModel
import io.github.mcrampon.pochette.Language
import io.github.mcrampon.pochette.R
import io.github.mcrampon.pochette.Screen
import io.github.mcrampon.pochette.Tab
import io.github.mcrampon.pochette.core.AlbumCard
import io.github.mcrampon.pochette.core.ArtistCard
import io.github.mcrampon.pochette.playback.NowPlaying

/**
 * The signed-in app: the tabs, the screen on top of the shown one, what's playing, and
 * messages. `offline`, out of Qobuz's reach, with the downloads.
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
fun SignedIn(model: AppModel, offline: Boolean) {
    val now by model.playback.now.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    val snackbars = remember { SnackbarHostState() }
    LaunchedEffect(notice) {
        notice?.let {
            snackbars.showSnackbar(it)
            model.noticeShown()
        }
    }
    val navigation = model.navigation
    // Each screen keeps its scroll while others are above it.
    val saved = rememberSaveableStateHolder()
    val back = { model.back()?.let(saved::removeState) }
    BackHandler(enabled = navigation.canGoBack) { back() }
    val fullScreen = navigation.top == Screen.NowPlaying

    Scaffold(
        bottomBar = {
            if (!fullScreen) {
                Column {
                    now?.let { playing ->
                        MiniPlayer(
                            playing,
                            onClick = { model.open(Screen.NowPlaying) },
                            onPlayPause = model.playback::playPause,
                            onNext = model.playback::next,
                        )
                    }
                    NavigationBar {
                        for (tab in Tab.entries) {
                            NavigationBarItem(
                                selected = tab == navigation.tab && !navigation.inSettings,
                                onClick = { navigation.select(tab).forEach(saved::removeState) },
                                icon = { Icon(painterResource(tab.icon), contentDescription = null) },
                                label = { Text(stringResource(tab.label)) },
                            )
                        }
                    }
                }
            } else {
                Spacer(Modifier.navigationBarsPadding())
            }
        },
        snackbarHost = { SnackbarHost(snackbars) },
        // The screens' own bars keep clear of the status bar; the bottom bar of the navigation bar.
        contentWindowInsets = WindowInsets(0),
    ) { padding ->
        val downloads by model.downloads.collectAsStateWithLifecycle()
        val library by model.library.collectAsStateWithLifecycle()
        val menu =
            MenuActions(
                offline = offline,
                // Something to listen to offline: albums downloaded, or the user's own.
                canGoOffline = downloads.done.isNotEmpty() || library.hasHere,
                inSettings = navigation.inSettings,
                goOffline = model::goOffline,
                goOnline = model::goOnline,
                settings = { model.open(Screen.Settings) },
                signOut = model::signOut,
            )
        Box(Modifier.fillMaxSize().padding(padding)) {
            CompositionLocalProvider(LocalMenu provides menu) {
                saved.SaveableStateProvider(navigation.topKey) {
                    Screen(model, navigation.top, now, offline, back = { back() })
                }
            }
        }
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
private fun Screen(model: AppModel, screen: Screen, now: NowPlaying?, offline: Boolean, back: () -> Unit) {
    // Changes as the plays do, here or as another device's arrive.
    val plays by model.sync.plays.collectAsStateWithLifecycle()
    val openAlbum = { album: AlbumCard -> model.open(Screen.Album(album.id, album)) }
    val openArtist = { artist: ArtistCard -> model.open(Screen.Artist(artist.id, artist.name)) }
    when (screen) {
        Screen.Albums -> {
            val library by model.library.collectAsStateWithLifecycle()
            val downloads by model.downloads.collectAsStateWithLifecycle()
            AlbumsScreen(
                library,
                model.view,
                offline,
                anyDownloaded = downloads.done.isNotEmpty(),
                AlbumsActions(
                    refresh = model::refresh,
                    show = model::show,
                    genres = model::libraryGenres,
                    decades = model::libraryDecades,
                    playRandom = model::playRandom,
                    goOnline = model::goOnline,
                    open = openAlbum,
                ),
            )
        }
        // What needs Qobuz says so, offline.
        Screen.Discover, Screen.Search -> if (offline) {
            NeedsConnection(onGoOnline = model::goOnline)
        } else if (screen == Screen.Discover) {
            DiscoverScreen(
                model.discover,
                DiscoverActions(
                    load = model::loadDiscover,
                    genres = model::genres,
                    picked = { model.settings.discoverGenres },
                    pick = model::pickGenres,
                    seeAll = { model.open(Screen.Section(it, model.settings.discoverGenres)) },
                    open = openAlbum,
                ),
            )
        } else {
            SearchScreen(model.found, onSearch = model::search, onOpenAlbum = openAlbum, onOpenArtist = openArtist)
        }
        Screen.Stats ->
            StatsScreen(
                model.statsPeriod,
                plays = plays,
                StatsActions(
                    load = model::stats,
                    pick = { model.statsPeriod = it },
                    openAlbum = openAlbum,
                    openArtist = { model.open(Screen.Artist(it.id, it.name)) },
                ),
            )
        Screen.NowPlaying -> {
            val playing = now
            if (playing == null) {
                // Stopped: nothing to show.
                LaunchedEffect(Unit) { back() }
            } else {
                NowPlayingScreen(
                    playing,
                    NowPlayingActions(
                        position = { model.playback.positionMs },
                        playPause = model.playback::playPause,
                        previous = model.playback::previous,
                        next = model.playback::next,
                        seekTo = model.playback::seekTo,
                        skipTo = model.playback::skipTo,
                        lyrics = model::lyrics,
                        quality = { model.settings.quality },
                        setQuality = { model.settings.quality = it },
                        openAlbum = { model.open(Screen.Album(playing.albumId, model.card(playing.albumId))) },
                        back = back,
                    ),
                )
            }
        }
        is Screen.Album -> {
            val downloads by model.downloads.collectAsStateWithLifecycle()
            val localVersion by model.localVersion.collectAsStateWithLifecycle()
            val going = screen.id in downloads.going
            val download =
                when {
                    screen.id in downloads.done -> DownloadState.Done
                    going -> downloads.going[screen.id]?.let { DownloadState.Going(it) } ?: DownloadState.Waiting
                    else -> DownloadState.None
                }
            AlbumScreen(
                screen.id,
                screen.preview,
                now,
                plays,
                download,
                localVersion,
                AlbumActions(
                    load = { model.album(screen.id) },
                    plays = { model.plays(screen.id) },
                    isFavorite = { model.isFavorite(screen.id) },
                    setFavorite = model::setFavorite,
                    play = model.playback::play,
                    playPause = model.playback::playPause,
                    openArtist = { id, name -> model.open(Screen.Artist(id, name)) },
                    download = model::download,
                    cancelDownload = { model.cancelDownload(screen.id) },
                    removeDownload = { model.removeDownload(screen.id) },
                    isRemote = { model.isRemote(screen.id) },
                    isReceived = { model.isReceived(screen.id) },
                    removeReceived = { model.removeReceived(screen.id) },
                    folders = { model.libraryFolders },
                    fetch = model::fetch,
                    back = back,
                ),
            )
        }
        is Screen.Artist ->
            ArtistScreen(
                screen.name,
                ArtistActions(
                    load = { model.artist(screen.id) },
                    openAlbum = openAlbum,
                    openArtist = openArtist,
                    seeAll = { kind, name -> model.open(Screen.Releases(screen.id, name, kind)) },
                    back = back,
                ),
            )
        is Screen.Track ->
            TrackScreen(
                TrackActions(
                    load = { model.track(screen.id) },
                    openAlbum = { model.open(Screen.Album(it)) },
                    back = back,
                ),
            )
        Screen.Settings -> {
            val status by model.sync.status.collectAsStateWithLifecycle()
            val context = LocalContext.current
            SettingsScreen(
                status,
                SettingsActions(
                    language = { Language.chosen(context) },
                    setLanguage = { Language.choose(context, it) },
                    setPairable = model::setPairable,
                    pair = model::pair,
                    answer = model::answerPairing,
                    dismiss = model::dismissPairing,
                    forget = model::forget,
                    normalize = { model.normalize },
                    folders = { model.libraryFolders },
                    addFolder = model::addLibraryFolder,
                    removeFolder = model::removeLibraryFolder,
                    setNormalize = { model.normalize = it },
                    background = { model.syncInBackground },
                    setBackground = { model.syncInBackground = it },
                    downloadQuality = { model.downloadQuality },
                    setDownloadQuality = { model.downloadQuality = it },
                    mobileData = { model.downloadOnMobileData },
                    setMobileData = { model.downloadOnMobileData = it },
                    downloadsSize = model::downloadsSize,
                    removeAllDownloads = model::removeAllDownloads,
                    back = back,
                ),
            )
        }
        is Screen.Section ->
            ListScreen(
                stringResource(title(screen.section)),
                null,
                model.list(screen),
                openAlbum,
                back,
                caption(screen.section),
                filters = {
                    // As in Discover, which shows the genres picked here too.
                    SectionGenres(model::genres, screen.genres) { picked ->
                        model.pickGenres(picked)
                        model.navigation.replaceTop(Screen.Section(screen.section, picked))
                    }
                },
            )
        is Screen.Releases -> ListScreen(stringResource(kindTitle(screen.kind)), screen.artistName, model.list(screen), openAlbum, back)
    }
}

/** In place of what needs Qobuz, offline. */
@Composable
private fun NeedsConnection(onGoOnline: () -> Unit) {
    Box(Modifier.fillMaxSize().statusBarsPadding()) {
        Column(
            Modifier.fillMaxSize().padding(32.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        ) {
            Text(stringResource(R.string.offline), style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
            Text(
                stringResource(R.string.needs_connection),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            TextButton(onClick = onGoOnline) { Text(stringResource(R.string.go_online)) }
        }
        // The menu of every page, where a top bar would have it.
        Box(Modifier.align(Alignment.TopEnd).padding(4.dp)) { AppMenu() }
    }
}
