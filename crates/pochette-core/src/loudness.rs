//! Playing albums at the same loudness: one gain for a whole album, so that its quiet songs
//! stay quiet next to its loud ones, as it was mastered.
//!
//! Qobuz measures each track, with `ReplayGain`, and not albums: an album's loudness is its
//! tracks', each counting for its length. That's how `ReplayGain` 2 measures an album too, so
//! this lands within a fraction of a dB of it.

use qobuz::models::Track;

/// What to multiply `tracks`' samples by, as one album, to bring it to `ReplayGain`'s loudness:
/// below 1 to turn it down, above to turn it up. Never so far up that its loudest sample
/// would clip, nor up at all without knowing its peaks. `None` when no track was measured.
#[must_use]
pub fn album_gain(tracks: &[Track]) -> Option<f64> {
    // Each track's power at its gain, a dB below being 10^(1/10) times less.
    let (mut weights, mut power, mut peak) = (0.0, 0.0, None::<f64>);
    for track in tracks {
        let Some(info) = track.audio_info else {
            continue;
        };
        let Some(gain) = info.gain.filter(|gain| gain.is_finite()) else {
            continue;
        };
        let weight = f64::from(track.duration.max(1));
        weights += weight;
        power += weight * 10f64.powf(-gain / 10.0);
        if let Some(track_peak) = info.peak.filter(|peak| peak.is_finite() && *peak > 0.0) {
            peak = Some(peak.map_or(track_peak, |peak| peak.max(track_peak)));
        }
    }
    if weights == 0.0 {
        return None;
    }
    let gain = -10.0 * (power / weights).log10();
    let factor = 10f64.powf(gain / 20.0);
    Some(factor.min(peak.map_or(1.0, f64::recip)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(duration: u32, gain: Option<f64>, peak: Option<f64>) -> Track {
        serde_json::from_value(serde_json::json!({
            "id": 1,
            "title": "A song",
            "track_number": 1,
            "duration": duration,
            "audio_info": {"replaygain_track_gain": gain, "replaygain_track_peak": peak},
        }))
        .unwrap()
    }

    fn db(factor: f64) -> f64 {
        20.0 * factor.log10()
    }

    #[test]
    fn one_track_gets_its_own_gain() {
        let factor = album_gain(&[track(200, Some(-7.0), Some(1.0))]).unwrap();
        assert!((db(factor) + 7.0).abs() < 1e-9);
    }

    #[test]
    fn tracks_count_for_their_length_and_power() {
        // A loud long track and a quiet short one: the album is about as loud as the long one,
        // a little louder for the power being what adds up, not the dBs.
        let factor = album_gain(&[
            track(300, Some(-8.0), Some(1.0)),
            track(100, Some(-2.0), Some(1.0)),
        ])
        .unwrap();
        let expected =
            -10.0 * ((300.0 * 10f64.powf(0.8) + 100.0 * 10f64.powf(0.2)) / 400.0).log10();
        assert!((db(factor) - expected).abs() < 1e-9);
        assert!(db(factor) < -6.0 && db(factor) > -8.0);
    }

    #[test]
    fn turns_up_only_as_far_as_the_loudest_peak() {
        // +6 dB would double the samples: a peak at 0.8 can only go to 1.25 times.
        let factor = album_gain(&[
            track(200, Some(6.0), Some(0.5)),
            track(200, Some(6.0), Some(0.8)),
        ])
        .unwrap();
        assert!((factor - 1.25).abs() < 1e-9);
    }

    #[test]
    fn without_peaks_never_turns_up() {
        assert!((album_gain(&[track(200, Some(4.0), None)]).unwrap() - 1.0).abs() < 1e-9);
        let down = album_gain(&[track(200, Some(-4.0), None)]).unwrap();
        assert!((db(down) + 4.0).abs() < 1e-9);
    }

    #[test]
    fn skips_tracks_without_a_gain() {
        let factor = album_gain(&[
            track(200, None, Some(1.0)),
            track(200, Some(-5.0), Some(0.9)),
        ])
        .unwrap();
        assert!((db(factor) + 5.0).abs() < 1e-9);
    }

    #[test]
    fn nothing_measured_is_left_alone() {
        assert_eq!(album_gain(&[]), None);
        assert_eq!(album_gain(&[track(200, None, None)]), None);
        let unmeasured: Track = serde_json::from_value(
            serde_json::json!({"id": 1, "title": "A song", "track_number": 1}),
        )
        .unwrap();
        assert_eq!(album_gain(&[unmeasured]), None);
    }
}
