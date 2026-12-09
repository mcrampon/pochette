package io.github.mcrampon.pochette.playback

import android.media.audiofx.LoudnessEnhancer
import android.util.Log
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import kotlin.math.log10
import kotlin.math.roundToInt

/** The key of the album's gain in its tracks' metadata extras: what to multiply its samples by. */
const val GAIN_EXTRA = "gain"

/**
 * Plays albums at the same loudness, when [enabled] says so: each at the gain its tracks carry, as the core
 * worked it out for the whole album.
 *
 * Turning down is the player's volume. Turning up, which a peak allows only so far, is Android's loudness
 * enhancer: Media3 leaves its own audio processors out for hi-res tracks, decoded to floats.
 */
@UnstableApi
class Loudness(private val player: ExoPlayer, private val enabled: () -> Boolean) : Player.Listener {
    private var enhancer: LoudnessEnhancer? = null

    init {
        player.addListener(this)
        update()
    }

    override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) = update()

    override fun onAudioSessionIdChanged(audioSessionId: Int) {
        enhancer?.release()
        enhancer = null
        update()
    }

    /** Play at the gain the setting and the track playing say. */
    fun update() {
        val gain =
            if (enabled()) {
                player.currentMediaItem?.mediaMetadata?.extras?.getFloat(GAIN_EXTRA, 1f) ?: 1f
            } else {
                1f
            }
        player.volume = gain.coerceIn(0f, 1f)
        // In millibels: hundredths of a dB.
        val boost = if (gain > 1f) (2000 * log10(gain)).roundToInt() else 0
        if (boost > 0) {
            enhancer()?.run {
                setTargetGain(boost)
                enabled = true
            }
        } else {
            enhancer?.enabled = false
        }
    }

    fun release() {
        player.removeListener(this)
        enhancer?.release()
        enhancer = null
    }

    /** The enhancer on the player's audio, made the first time an album needs turning up. */
    private fun enhancer(): LoudnessEnhancer? =
        enhancer ?: try {
            LoudnessEnhancer(player.audioSessionId).also { enhancer = it }
        } catch (e: RuntimeException) {
            // Some phones don't have it: the album plays at its own loudness, not louder.
            Log.w("Pochette", "No loudness enhancer: quiet albums aren't turned up", e)
            null
        }
}
