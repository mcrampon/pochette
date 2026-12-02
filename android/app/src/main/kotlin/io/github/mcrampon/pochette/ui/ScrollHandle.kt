package io.github.mcrampon.pochette.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlin.math.roundToInt

/** How many screens long a list must be for the handle to show. */
private const val SCREENS = 4

/** How long the handle stays once the list stops. */
private const val LINGER_MS = 750L

/** What the finger grabs: larger than what shows. */
private val GRIP_WIDTH = 56.dp
private val GRIP_HEIGHT = 72.dp

/** What shows: a tab against the edge, over the list. */
private val TAB_WIDTH = 32.dp
private val TAB_HEIGHT = 56.dp

/**
 * A handle on the right edge of a long grid, to grab and drag through it at once. It shows
 * while the grid scrolls, and for a moment after, when it's several screens long.
 */
@Composable
fun BoxScope.ScrollHandle(state: LazyGridState) =
    ScrollHandle(state) { state.scrollToItem(itemAt(it, state.layoutInfo.totalItemsCount)) }

/** The same, for a list. */
@Composable
fun BoxScope.ScrollHandle(state: LazyListState) =
    ScrollHandle(state) { state.scrollToItem(itemAt(it, state.layoutInfo.totalItemsCount)) }

/** The item `fraction` of the way through `count` of them. */
private fun itemAt(fraction: Float, count: Int): Int = (fraction * (count - 1)).roundToInt().coerceAtLeast(0)

@Composable
private fun BoxScope.ScrollHandle(state: ScrollableState, jumpTo: suspend (Float) -> Unit) {
    val indicator = state.scrollIndicatorState ?: return
    val long by remember(indicator) {
        derivedStateOf { indicator.viewportSize > 0 && indicator.contentSize >= indicator.viewportSize * SCREENS }
    }
    // How far down the list is, from 0 to 1, as the list has it, or as the finger has it.
    val scrolled by remember(indicator) {
        derivedStateOf {
            val range = indicator.contentSize - indicator.viewportSize
            if (range > 0) (indicator.scrollOffset.toFloat() / range).coerceIn(0f, 1f) else 0f
        }
    }
    var dragging by remember { mutableStateOf(false) }
    var dragged by remember { mutableFloatStateOf(0f) }
    var shown by remember { mutableStateOf(false) }
    var track by remember { mutableIntStateOf(0) }

    LaunchedEffect(state) {
        snapshotFlow { state.isScrollInProgress || dragging }.collectLatest { moving ->
            if (moving) {
                shown = true
            } else {
                delay(LINGER_MS)
                shown = false
            }
        }
    }
    // Where the finger is, the list goes, the latest place first.
    LaunchedEffect(state) {
        snapshotFlow { if (dragging) dragged else null }.filterNotNull().collect { jumpTo(it) }
    }

    val grip = with(LocalDensity.current) { GRIP_HEIGHT.roundToPx() }
    AnimatedVisibility(
        visible = long && (shown || dragging),
        enter = fadeIn(tween(150)),
        exit = fadeOut(tween(250)),
        modifier = Modifier.align(Alignment.TopEnd).fillMaxHeight().padding(vertical = 8.dp),
    ) {
        Box(Modifier.fillMaxHeight().onSizeChanged { track = it.height }) {
            val room = (track - grip).coerceAtLeast(0)
            Box(
                Modifier
                    .offset { IntOffset(0, ((if (dragging) dragged else scrolled) * room).roundToInt()) }
                    .size(GRIP_WIDTH, GRIP_HEIGHT)
                    // Not the system's back gesture, which starts from the edges too.
                    .systemGestureExclusion()
                    .pointerInput(state) {
                        detectVerticalDragGestures(
                            onDragStart = {
                                dragged = scrolled
                                dragging = true
                            },
                            onDragEnd = { dragging = false },
                            onDragCancel = { dragging = false },
                        ) { change, delta ->
                            change.consume()
                            val room = (track - grip).coerceAtLeast(1)
                            dragged = (dragged + delta / room).coerceIn(0f, 1f)
                        }
                    },
                contentAlignment = Alignment.CenterEnd,
            ) {
                Tab(dragging)
            }
        }
    }
}

/** The tab, rounded on the list's side, with arrows up and down: the accent's while it's held. */
@Composable
private fun Tab(held: Boolean) {
    val colors = MaterialTheme.colorScheme
    val fill = if (held) colors.primary else colors.secondaryContainer
    val arrows = if (held) colors.onPrimary else colors.onSecondaryContainer
    val shape = RoundedCornerShape(topStart = TAB_HEIGHT / 2, bottomStart = TAB_HEIGHT / 2)
    Canvas(
        Modifier
            .size(TAB_WIDTH, TAB_HEIGHT)
            .shadow(4.dp, shape)
            .background(fill, shape),
    ) {
        val stroke = Stroke(width = 2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round)
        // A little right of the middle, as the round side takes room.
        val x = size.width / 2 + 2.dp.toPx()
        val half = 5.dp.toPx()
        val rise = 4.dp.toPx()
        val gap = 6.dp.toPx()
        val middle = size.height / 2
        for (direction in listOf(-1f, 1f)) {
            val tip = middle + direction * (gap + rise)
            val base = middle + direction * gap
            drawPath(
                Path().apply {
                    moveTo(x - half, base)
                    lineTo(x, tip)
                    lineTo(x + half, base)
                },
                arrows,
                style = stroke,
            )
        }
    }
}
