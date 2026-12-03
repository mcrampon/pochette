package io.github.mcrampon.pochette.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import io.github.mcrampon.pochette.R

/**
 * What the menu of every page offers: going offline, with `canGoOffline`, or online, the
 * settings, but on the settings themselves, signing out.
 */
class MenuActions(
    val offline: Boolean,
    val canGoOffline: Boolean,
    val inSettings: Boolean,
    val goOffline: () -> Unit,
    val goOnline: () -> Unit,
    val settings: () -> Unit,
    val signOut: () -> Unit,
)

/** The menu's actions, which the frame around the pages gives them. */
val LocalMenu = compositionLocalOf<MenuActions?> { null }

/** The menu of every page, at the end of its top bar. */
@Composable
fun AppMenu() {
    val actions = LocalMenu.current ?: return
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) { Icon(painterResource(R.drawable.ic_more_vert), contentDescription = stringResource(R.string.more)) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            if (actions.offline || actions.canGoOffline) {
                DropdownMenuItem(text = { Text(stringResource(if (actions.offline) R.string.go_online else R.string.go_offline)) }, onClick = {
                    open = false
                    if (actions.offline) actions.goOnline() else actions.goOffline()
                })
            }
            if (!actions.inSettings) {
                DropdownMenuItem(text = { Text(stringResource(R.string.settings)) }, onClick = {
                    open = false
                    actions.settings()
                })
            }
            DropdownMenuItem(text = { Text(stringResource(R.string.sign_out)) }, onClick = {
                open = false
                actions.signOut()
            })
        }
    }
}
