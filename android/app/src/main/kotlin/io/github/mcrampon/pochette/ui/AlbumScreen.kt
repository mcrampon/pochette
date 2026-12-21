package io.github.mcrampon.pochette.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.mcrampon.pochette.R
import io.github.mcrampon.pochette.folderLabel
import io.github.mcrampon.pochette.core.AlbumCard
import io.github.mcrampon.pochette.core.AlbumPage
import io.github.mcrampon.pochette.core.PochetteException
import io.github.mcrampon.pochette.core.Plays
import io.github.mcrampon.pochette.core.TrackRow
import io.github.mcrampon.pochette.core.ago
import io.github.mcrampon.pochette.core.playCount
import io.github.mcrampon.pochette.core.trackDuration
import io.github.mcrampon.pochette.core.albumLink
import io.github.mcrampon.pochette.core.isLocalAlbum
import io.github.mcrampon.pochette.playback.NowPlaying
import androidx.compose.ui.res.stringResource

/** What can be asked of the album page. */
class AlbumActions(
    val load: suspend () -> AlbumPage,
    val plays: () -> Plays,
    val isFavorite: () -> Boolean,
    val setFavorite: (AlbumCard, Boolean, failed: () -> Unit) -> Unit,
    val play: (AlbumPage, from: ULong?) -> Unit,
    val playPause: () -> Unit,
    val openArtist: (id: ULong, name: String) -> Unit,
    val download: (AlbumCard) -> Unit,
    /** Stop downloading the album, and remove what's there of it. */
    val cancelDownload: () -> Unit,
    val removeDownload: () -> Unit,
    /** Whether the album is on another device, and not here. */
    val isRemote: () -> Boolean,
    /** Whether the album came from another device, and is here. */
    val isReceived: () -> Boolean,
    /** Remove the album, which came from another device, from the phone. */
    val removeReceived: () -> Unit,
    /** The library folders, as paths on the phone: an album from another device goes in one. */
    val folders: () -> List<String>,
    /** Fetch the album from the device it's on, into a library folder. */
    val fetch: (AlbumPage, folder: String) -> Unit,
    val back: () -> Unit,
)

/** Where the album's download is. */
sealed interface DownloadState {
    data object None : DownloadState

    /** Waiting to start, as for Wi-Fi. */
    data object Waiting : DownloadState

    /** How much is there, from 0 to 1. */
    data class Going(val fraction: Float) : DownloadState

    data object Done : DownloadState
}

/** Download the album, see how it goes and stop it, or remove it once downloaded. */
@Composable
private fun DownloadButton(state: DownloadState, onDownload: () -> Unit, onCancel: () -> Unit, onRemove: () -> Unit) {
    when (state) {
        DownloadState.None ->
            IconButton(onClick = onDownload) {
                Icon(painterResource(R.drawable.ic_download), contentDescription = stringResource(R.string.download))
            }
        DownloadState.Waiting, is DownloadState.Going -> {
            val description =
                stringResource(if (state is DownloadState.Waiting) R.string.download_waiting else R.string.downloading_cancel)
            IconButton(onClick = onCancel, modifier = Modifier.semantics { contentDescription = description }) {
                if (state is DownloadState.Going) {
                    CircularProgressIndicator(progress = { state.fraction }, modifier = Modifier.size(24.dp), strokeWidth = 3.dp)
                } else {
                    CircularProgressIndicator(modifier = Modifier.size(24.dp), strokeWidth = 3.dp)
                }
            }
        }
        DownloadState.Done ->
            IconButton(onClick = onRemove) {
                Icon(
                    painterResource(R.drawable.ic_download_done),
                    contentDescription = stringResource(R.string.downloaded_remove),
                    tint = MaterialTheme.colorScheme.primary,
                )
            }
    }
}

/** Offer to send `card`'s link, with a word on it, through the apps that can. */
private fun shareAlbum(context: Context, card: AlbumCard) {
    val text = context.getString(R.string.share_album_text, card.title, card.artist, albumLink(card.id))
    val send =
        Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, text)
        }
    context.startActivity(Intent.createChooser(send, null))
}

private sealed interface Load {
    data object Pending : Load

    data class Done(val page: AlbumPage) : Load

    data class Failed(val error: String) : Load
}

/** An album: what it is, its tracks to play from, and Qobuz's review. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AlbumScreen(
    id: String,
    preview: AlbumCard?,
    now: NowPlaying?,
    /** Changes as the plays do, here or on another device. */
    playsVersion: Int,
    downloadState: DownloadState,
    /** Changes as the local albums do, or the other devices': one fetched is here. */
    localVersion: Int,
    actions: AlbumActions,
) {
    var removing by remember { mutableStateOf(false) }
    // Fetching from another device, into which library folder.
    var fetching by remember { mutableStateOf<AlbumPage?>(null) }
    fetching?.let { remote ->
        FolderDialog(actions.folders(), onPick = { folder ->
            fetching = null
            actions.fetch(remote, folder)
        }, onDismiss = { fetching = null })
    }
    if (removing) {
        AlertDialog(
            onDismissRequest = { removing = false },
            title = { Text(stringResource(R.string.remove_download_question)) },
            text = { Text(stringResource(R.string.remove_download_detail)) },
            confirmButton = {
                TextButton(onClick = {
                    removing = false
                    actions.removeDownload()
                }) { Text(stringResource(R.string.remove)) }
            },
            dismissButton = { TextButton(onClick = { removing = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    var removingCopy by remember { mutableStateOf(false) }
    if (removingCopy) {
        AlertDialog(
            onDismissRequest = { removingCopy = false },
            title = { Text(stringResource(R.string.remove_copy_question)) },
            text = { Text(stringResource(R.string.remove_copy_detail)) },
            confirmButton = {
                TextButton(onClick = {
                    removingCopy = false
                    actions.removeReceived()
                    // Its page shows what's here no more.
                    actions.back()
                }) { Text(stringResource(R.string.remove)) }
            },
            dismissButton = { TextButton(onClick = { removingCopy = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    var attempt by remember { mutableIntStateOf(0) }
    // Once fetched, it's here: its page changes.
    val remote = remember(id, localVersion) { actions.isRemote() }
    // Fetched from another device: its copy here can go.
    val received = remember(id, localVersion) { actions.isReceived() }
    val load by produceState<Load>(Load.Pending, id, attempt, remote) {
        value =
            try {
                Load.Done(actions.load())
            } catch (err: PochetteException) {
                Load.Failed(err.message.orEmpty())
            }
    }
    val page = (load as? Load.Done)?.page
    val card = page?.card ?: preview
    var favorite by rememberSaveable(id) { mutableStateOf(actions.isFavorite()) }
    val ours = now?.albumId == id
    val context = LocalContext.current
    // The download's notification, which Android 13 and later ask leave for: it downloads either way.
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    val download = { album: AlbumCard ->
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        actions.download(album)
    }
    val fetch = { remotePage: AlbumPage ->
        val folders = actions.folders()
        if (folders.size == 1) actions.fetch(remotePage, folders.first()) else fetching = remotePage
    }
    val remotePage = page?.takeIf { it.deviceId != null }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {},
                navigationIcon = {
                    IconButton(onClick = actions.back) {
                        Icon(painterResource(R.drawable.ic_arrow_back), contentDescription = stringResource(R.string.back))
                    }
                },
                actions = {
                    // The user's own files: on the phone already, and not Qobuz's to share or keep.
                    val qobuz = card != null && !isLocalAlbum(card.id)
                    if (qobuz && card.streamable) {
                        DownloadButton(downloadState, onDownload = { download(card) }, onCancel = actions.cancelDownload, onRemove = { removing = true })
                    }
                    // On another device: fetched to play.
                    if (remotePage != null) {
                        DownloadButton(downloadState, onDownload = { fetch(remotePage) }, onCancel = actions.cancelDownload, onRemove = {})
                    } else if (received) {
                        DownloadButton(DownloadState.Done, onDownload = {}, onCancel = {}, onRemove = { removingCopy = true })
                    }
                    if (qobuz) {
                        IconButton(onClick = { shareAlbum(context, card) }) {
                            Icon(painterResource(R.drawable.ic_share), contentDescription = stringResource(R.string.share_album))
                        }
                        IconButton(onClick = {
                            favorite = !favorite
                            actions.setFavorite(card, favorite) { favorite = !favorite }
                        }) {
                            Icon(
                                painterResource(if (favorite) R.drawable.ic_favorite else R.drawable.ic_favorite_border),
                                contentDescription = stringResource(if (favorite) R.string.remove_from_favorites else R.string.add_to_favorites),
                                tint = if (favorite) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    AppMenu()
                },
            )
        },
        contentWindowInsets = WindowInsets(0),
    ) { padding ->
        val list = rememberLazyListState()
        Box(Modifier.fillMaxSize().padding(padding)) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = 32.dp)) {
                item {
                    Header(card, page, ours, now, playsVersion, actions, onFetch = remotePage?.let { { fetch(it) } }.takeIf { downloadState == DownloadState.None })
                }
                when (val current = load) {
                    Load.Pending ->
                        item {
                            Box(Modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) {
                                CircularProgressIndicator()
                            }
                        }
                    is Load.Failed ->
                        item {
                            Column(
                                Modifier.fillMaxWidth().padding(32.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Text(
                                    stringResource(R.string.cant_load_tracks, current.error),
                                    textAlign = TextAlign.Center,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                TextButton(onClick = { attempt++ }) { Text(stringResource(R.string.try_again)) }
                            }
                        }
                    is Load.Done -> {
                        tracks(
                            current.page,
                            playing = now?.trackId.takeIf { ours },
                            onPlay = if (current.page.deviceId == null) { track: ULong -> actions.play(current.page, track) } else null,
                        )
                        about(current.page)
                    }
                }
            }
            ScrollHandle(list)
        }
    }
}

@Composable
private fun Header(
    card: AlbumCard?,
    page: AlbumPage?,
    ours: Boolean,
    now: NowPlaying?,
    playsVersion: Int,
    actions: AlbumActions,
    /** Fetch it from the device it's on, when it's there and not coming. */
    onFetch: (() -> Unit)?,
) {
    val plays = remember(playsVersion, page) { actions.plays() }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            // Not taller than most of the window, as in landscape.
            val most = with(LocalDensity.current) { (LocalWindowInfo.current.containerSize.height * 0.6f).toDp() }
            Cover(card?.coverLarge ?: card?.cover, Modifier.widthIn(max = minOf(360.dp, most)).fillMaxWidth(), corner = 12)
        }
        Spacer(Modifier.height(16.dp))
        val kicker = listOfNotNull(page?.kind ?: stringResource(R.string.album), card?.year).joinToString(" · ").uppercase()
        Text(kicker, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
        Text(card?.title.orEmpty(), style = MaterialTheme.typography.headlineSmall)
        // A link to the artist's page, when Qobuz knows them: not for the user's own files.
        val linked = card != null && card.artistId != 0uL
        Text(
            card?.artist.orEmpty(),
            style = MaterialTheme.typography.titleMedium,
            color = if (linked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            modifier =
                Modifier
                    .clip(RoundedCornerShape(4.dp))
                    .clickable(enabled = linked) { card?.let { actions.openArtist(it.artistId, it.artist) } },
        )
        Spacer(Modifier.height(4.dp))
        val details = listOfNotNull(card?.genre, page?.label).joinToString(" · ")
        if (details.isNotEmpty()) Dim(details)
        if (page != null) Dim("${page.trackCount} · ${page.length}")
        plays.last?.let { Dim(stringResource(R.string.plays_last_played, playCount(plays.count), ago(it))) }
        val quality = card?.hires?.let { stringResource(R.string.hi_res_quality, it) } ?: page?.quality
        if (quality != null) {
            Surface(
                color = MaterialTheme.colorScheme.secondaryContainer,
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.padding(top = 6.dp),
            ) {
                Text(
                    quality,
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                )
            }
        }
        val playing = ours && now?.playing == true
        val device = page?.device
        if (device != null) {
            Dim(stringResource(R.string.on_device, device))
            // Coming, the top bar says how far.
            Button(onClick = { onFetch?.invoke() }, enabled = onFetch != null, modifier = Modifier.padding(top = 12.dp)) {
                Icon(painterResource(R.drawable.ic_download), contentDescription = null, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.download))
            }
        } else {
            Button(
                onClick = { if (ours) actions.playPause() else page?.let { actions.play(it, null) } },
                enabled = page?.tracks?.any { it.streamable } == true,
                modifier = Modifier.padding(top = 12.dp),
            ) {
                Icon(
                    painterResource(if (playing) R.drawable.ic_pause else R.drawable.ic_play),
                    contentDescription = null,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(8.dp))
                Text(stringResource(if (playing) R.string.pause else R.string.play))
            }
        }
        if (ours && now?.error != null) {
            Text(stringResource(now.error), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
        }
        Spacer(Modifier.height(16.dp))
    }
}

@Composable
private fun Dim(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/**
 * Which library folder an album from another device goes in, `folders` as paths on the phone: none yet, it says where
 * to add one.
 */
@Composable
private fun FolderDialog(folders: List<String>, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.fetch_where)) },
        text = {
            if (folders.isEmpty()) {
                Text(stringResource(R.string.fetch_no_folder))
            } else {
                Column {
                    Text(stringResource(R.string.fetch_where_detail), modifier = Modifier.padding(bottom = 8.dp))
                    for (folder in folders) {
                        Text(
                            folderLabel(folder),
                            style = MaterialTheme.typography.bodyLarge,
                            modifier =
                                Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(8.dp))
                                    .clickable { onPick(folder) }
                                    .padding(vertical = 12.dp, horizontal = 8.dp),
                        )
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** The tracks, under a heading per disc when there are several, and per work for classical pieces. */
/** The tracks, which play from `onPlay`, if they can. */
private fun LazyListScope.tracks(page: AlbumPage, playing: ULong?, onPlay: ((ULong) -> Unit)?) {
    var disc = 0u
    var work: String? = null
    for (track in page.tracks) {
        if (page.discs > 1u && track.disc != disc) {
            // Not `disc`, which the loop changes before the heading shows.
            val number = track.disc
            disc = number
            work = null
            item(key = "disc/$number") { DiscHeading(stringResource(R.string.disc, number.toInt())) }
        }
        val trackWork = track.work
        if (trackWork != null && trackWork != work) {
            item(key = "work/${track.id}") {
                Text(
                    trackWork,
                    style = MaterialTheme.typography.bodyMedium,
                    fontStyle = FontStyle.Italic,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp),
                )
            }
        }
        work = trackWork
        item(key = track.id.toString()) {
            Track(track, page.card.artist, playing = track.id == playing, onClick = onPlay?.let { { it(track.id) } })
        }
    }
}

@Composable
private fun Track(track: TrackRow, albumArtist: String, playing: Boolean, onClick: (() -> Unit)?) {
    val color = if (playing) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = track.streamable && onClick != null, onClick = { onClick?.invoke() })
            .alpha(if (track.streamable) 1f else 0.4f)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.width(28.dp)) {
            if (playing) {
                Icon(painterResource(R.drawable.ic_graphic_eq), contentDescription = stringResource(R.string.playing), tint = color, modifier = Modifier.size(18.dp))
            } else {
                Text(track.number.toString(), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(track.title, color = color, style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            // The performer, when it isn't the album's artist, as on compilations.
            track.performer?.takeIf { it != albumArtist }?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (track.explicit) {
            Surface(color = MaterialTheme.colorScheme.surfaceVariant, shape = RoundedCornerShape(3.dp)) {
                Text(stringResource(R.string.explicit), style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 4.dp))
            }
        }
        Text(trackDuration(track.duration), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

private fun LazyListScope.about(page: AlbumPage) {
    page.description?.let { review ->
        item(key = "about") {
            Column(Modifier.padding(horizontal = 16.dp).padding(top = 24.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.about_album), style = MaterialTheme.typography.titleMedium)
                Text(review, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
    page.copyright?.let { copyright ->
        item(key = "copyright") {
            Text(
                copyright,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 16.dp).padding(top = 16.dp),
            )
        }
    }
}

@Composable
private fun DiscHeading(text: String) {
    Text(text, style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp))
}
