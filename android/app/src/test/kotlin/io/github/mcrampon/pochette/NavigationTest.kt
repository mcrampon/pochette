package io.github.mcrampon.pochette

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class NavigationTest {
    @Test
    fun settingsAreInNoTabsStack() {
        val navigation = Navigation()
        navigation.open(Screen.Settings)
        assertEquals(Screen.Settings, navigation.top)
        navigation.select(Tab.Discover)
        navigation.open(Screen.Album("1"))
        navigation.select(Tab.Albums)
        assertEquals(Screen.Albums, navigation.top)
    }

    @Test
    fun backOrTheSameTabLeavesTheSettings() {
        val navigation = Navigation()
        navigation.open(Screen.Album("1"))
        navigation.open(Screen.Settings)
        navigation.back()
        assertEquals(Screen.Album("1"), navigation.top)

        navigation.open(Screen.Settings)
        navigation.select(Tab.Albums)
        // As it was: not back to its first screen.
        assertEquals(Screen.Album("1"), navigation.top)
        assertFalse(navigation.inSettings)
    }

    @Test
    fun openingAPageLeavesTheSettings() {
        val navigation = Navigation()
        navigation.open(Screen.Settings)
        navigation.open(Screen.NowPlaying)
        assertEquals(Screen.NowPlaying, navigation.top)
        navigation.back()
        assertEquals(Screen.Albums, navigation.top)
    }
}
