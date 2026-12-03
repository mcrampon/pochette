package io.github.mcrampon.pochette.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.unit.dp
import io.github.mcrampon.pochette.Load
import io.github.mcrampon.pochette.R
import io.github.mcrampon.pochette.core.AlbumCard
import io.github.mcrampon.pochette.core.AlbumList
import io.github.mcrampon.pochette.core.Discover
import io.github.mcrampon.pochette.core.Genre
import io.github.mcrampon.pochette.core.PochetteException
import io.github.mcrampon.pochette.core.Section
import androidx.annotation.StringRes
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource

/** What can be asked of Discover. */
class DiscoverActions(
    val load: () -> Unit,
    val genres: suspend () -> List<Genre>,
    val picked: () -> List<ULong>,
    val pick: (List<ULong>) -> Unit,
    val seeAll: (Section) -> Unit,
    val open: (AlbumCard) -> Unit,
)

/** What Qobuz puts forward: new releases, awarded albums and essentials, in the genres picked. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DiscoverScreen(discover: Load<Discover>, actions: DiscoverActions) {
    LaunchedEffect(Unit) { if (discover !is Load.Done) actions.load() }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.tab_discover)) },
                actions = { AppMenu() },
            )
        },
        contentWindowInsets = WindowInsets(0),
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            SectionGenres(actions.genres, actions.picked(), onPick = actions.pick)
            PullToRefreshBox(isRefreshing = false, onRefresh = actions.load, modifier = Modifier.fillMaxWidth().weight(1f)) {
                when (discover) {
                    Load.Pending -> Loading()
                    is Load.Failed -> Failed(stringResource(R.string.cant_load_discover, discover.error), onRetry = actions.load)
                    is Load.Done ->
                        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                            for ((index, entry) in sections(discover.value).withIndex()) {
                                val (section, list) = entry
                                item(key = section.name) {
                                    Column {
                                        // Right under the genres: nothing above to stand apart from.
                                        Heading(stringResource(title(section)), onSeeAll = { actions.seeAll(section) }.takeIf { list.hasMore }, first = index == 0)
                                        AlbumShelf(list.albums, onOpen = actions.open, rows = 2, caption = caption(section))
                                    }
                                }
                            }
                        }
                }
            }
        }
    }
}

private fun sections(discover: Discover): List<Pair<Section, AlbumList>> =
    listOf(
        Section.NEW_RELEASES to discover.newReleases,
        Section.PRESS_AWARDS to discover.pressAwards,
        Section.ALBUM_OF_THE_WEEK to discover.albumOfTheWeek,
        Section.IDEAL_DISCOGRAPHY to discover.idealDiscography,
    ).filter { it.second.albums.isNotEmpty() }

/** What tiles say under the artist: in the Press Awards, which awards. */
fun caption(section: Section): Caption = if (section == Section.PRESS_AWARDS) awards else { _ -> null }

@StringRes
fun title(section: Section) =
    when (section) {
        Section.NEW_RELEASES -> R.string.new_releases
        Section.PRESS_AWARDS -> R.string.press_awards
        Section.ALBUM_OF_THE_WEEK -> R.string.album_of_the_week
        Section.IDEAL_DISCOGRAPHY -> R.string.ideal_discography
    }

/** Opens the genres to show, colored when some are `picked`. */
@Composable
private fun GenresChip(genres: suspend () -> List<Genre>, picked: List<ULong>, onClick: () -> Unit) {
    // One picked shows by its name, as in the Albums tab.
    val one = picked.singleOrNull()
    val name by produceState<String?>(null, one) {
        value =
            one?.let { id ->
                try {
                    genres().firstOrNull { it.id == id }?.name
                } catch (err: PochetteException) {
                    null
                }
            }
    }
    MenuChip(
        label =
            when {
                picked.isEmpty() -> stringResource(R.string.genres)
                else -> name ?: pluralStringResource(R.plurals.genres_picked, picked.size, picked.size)
            },
        on = picked.isNotEmpty(),
        onClick = onClick,
    )
}

/** The genres to show, none for all, under the top bar: in Discover, and a section's "See All", which share them. */
@Composable
fun SectionGenres(genres: suspend () -> List<Genre>, picked: List<ULong>, onPick: (List<ULong>) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp)) {
        GenresChip(genres, picked, onClick = { picking = true })
    }
    if (picking) GenresDialog(genres, picked, onPick, onDismiss = { picking = false })
}

/** The genres to show, none for all. */
@Composable
private fun GenresDialog(genres: suspend () -> List<Genre>, picked: List<ULong>, onPick: (List<ULong>) -> Unit, onDismiss: () -> Unit) {
    val resources = LocalResources.current
    val options by produceState<Load<List<Pair<ULong, String>>>>(Load.Pending) {
        value =
            try {
                Load.Done(genres().map { it.id to it.name })
            } catch (err: PochetteException) {
                Load.Failed(resources.getString(R.string.cant_load_genres, err.message.orEmpty()))
            }
    }
    ChecklistDialog(stringResource(R.string.genres), options, picked, all = stringResource(R.string.all_genres), onPick = onPick, onDismiss = onDismiss)
}
