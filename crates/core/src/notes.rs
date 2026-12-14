// SPDX-License-Identifier: GPL-3.0-or-later
//! Photo notes: short, style-neutral checks ("too dark", "eyes out of focus") from the
//! histogram, EXIF numbers and the cull measurement. Pure; the text lives in `NOTES`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::cull::Suggestion;
use crate::preview::Histogram;
use serde::{Deserialize, Serialize};

/// Clipping trigger: `CLIP_DIV × luma[edge] > N` (S12 §2.1 item 4).
pub const CLIP_DIV: u64 = 200;
/// Median bin at or below this is "dark" (S12 §2.1 item 4).
pub const DARK_MEDIAN: usize = 50;
/// Median bin at or above this is "bright"; the mirror of `DARK_MEDIAN` (new; S12 §2.1 item 4).
pub const BRIGHT_MEDIAN: usize = 205;
/// ISO at or above this with no luminance noise reduction is noisy (S12 §2.1 item 4).
pub const HIGH_ISO: u32 = 3200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warn,
    Info,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Note {
    /// Like `notes.dark_photo`.
    pub id: String,
    pub severity: Severity,
    pub text: String,
    /// The edit control id that helps, if any.
    pub control: Option<String>,
}

/// (id, severity, text, control): the single source of truth; docs/v2/guidance-text.md mirrors it.
const NOTES: &[(&str, Severity, &str, Option<&str>)] = &[
    (
        "notes.highlights_clipped",
        Severity::Warn,
        "The brightest parts have lost their detail.",
        Some("basic.highlights"),
    ),
    (
        "notes.shadows_clipped",
        Severity::Warn,
        "The darkest parts have lost their detail.",
        Some("basic.shadows"),
    ),
    (
        "notes.dark_photo",
        Severity::Warn,
        "This photo looks too dark.",
        Some("basic.exposure_ev"),
    ),
    (
        "notes.bright_photo",
        Severity::Warn,
        "This photo looks too bright.",
        Some("basic.exposure_ev"),
    ),
    (
        "notes.high_iso_noise",
        Severity::Info,
        "Taken at high ISO, so it may look grainy.",
        Some("detail.nr.luma"),
    ),
    (
        "notes.eyes_closed",
        Severity::Warn,
        "Someone's eyes are closed.",
        None,
    ),
    (
        "notes.eyes_soft",
        Severity::Warn,
        "The eyes look out of focus.",
        None,
    ),
    (
        "notes.subject_soft",
        Severity::Warn,
        "The subject looks out of focus.",
        None,
    ),
    (
        "notes.photo_soft",
        Severity::Warn,
        "The photo looks blurry.",
        None,
    ),
    (
        "notes.softer_than_burst",
        Severity::Info,
        "A similar frame in this burst is sharper.",
        None,
    ),
    (
        "notes.slow_shutter",
        Severity::Info,
        "The shutter was slow for this lens, so this may be motion blur.",
        None,
    ),
];

fn note(id: &str) -> Note {
    match NOTES.iter().find(|n| n.0 == id) {
        Some((id, severity, text, control)) => Note {
            id: (*id).into(),
            severity: *severity,
            text: (*text).into(),
            control: control.map(Into::into),
        },
        // An unknown id is a programming error; show it rather than panic.
        None => Note {
            id: id.into(),
            severity: Severity::Info,
            text: id.into(),
            control: None,
        },
    }
}

/// Exposure and noise notes from the luma histogram (256 bins) and EXIF ISO.
pub fn exposure_notes(h: &Histogram, iso: Option<u32>, nr_luma: f32) -> Vec<Note> {
    let n: u64 = h.luma.iter().map(|&c| u64::from(c)).sum();
    if n == 0 {
        return Vec::new();
    }
    let bin = |i: usize| u64::from(h.luma.get(i).copied().unwrap_or(0));
    let mut out = Vec::new();
    if CLIP_DIV * bin(255) > n {
        out.push(note("notes.highlights_clipped"));
    }
    if CLIP_DIV * bin(0) > n {
        out.push(note("notes.shadows_clipped"));
    }
    let mut cum = 0u64;
    let median = h.luma.iter().position(|&c| {
        cum += u64::from(c);
        2 * cum >= n
    });
    match median {
        Some(b) if b <= DARK_MEDIAN => out.push(note("notes.dark_photo")),
        Some(b) if b >= BRIGHT_MEDIAN => out.push(note("notes.bright_photo")),
        _ => {}
    }
    if iso.is_some_and(|i| i >= HIGH_ISO) && nr_luma == 0.0 {
        out.push(note("notes.high_iso_noise"));
    }
    out
}

/// Focus notes from the cull measurement. A soft result with a shutter slower than the
/// reciprocal of the focal length (1/f s) also hints at motion blur.
pub fn focus_notes(s: &Suggestion, shutter_s: Option<f32>, focal_mm: Option<f32>) -> Vec<Note> {
    let mut out = Vec::new();
    if s.tag == "eyes_closed" || s.faces.iter().any(|f| f.main && f.eyes_closed) {
        out.push(note("notes.eyes_closed"));
    }
    let eyes_soft = s.faces.iter().any(|f| f.main && f.soft);
    if eyes_soft {
        out.push(note("notes.eyes_soft"));
    }
    if s.tag == "blurry" {
        if s.basis == "faces" || s.basis == "animals" {
            if !eyes_soft {
                out.push(note("notes.subject_soft"));
            }
        } else {
            out.push(note("notes.photo_soft"));
        }
    }
    if s.tag == "softer" {
        out.push(note("notes.softer_than_burst"));
    }
    let soft = out.iter().any(|n| {
        matches!(
            n.id.as_str(),
            "notes.eyes_soft"
                | "notes.subject_soft"
                | "notes.photo_soft"
                | "notes.softer_than_burst"
        )
    });
    if let (true, Some(t), Some(f)) = (soft, shutter_s, focal_mm) {
        if f > 0.0 && t > 1.0 / f {
            out.push(note("notes.slow_shutter"));
        }
    }
    out
}

/// `Warn` if any note warns, else `Info` if there are any, else `None`.
pub fn worst(notes: &[Note]) -> Option<Severity> {
    if notes.iter().any(|n| n.severity == Severity::Warn) {
        Some(Severity::Warn)
    } else if notes.is_empty() {
        None
    } else {
        Some(Severity::Info)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::cull::FaceNote;

    fn hist(bins: &[(usize, u32)]) -> Histogram {
        let mut luma = vec![0u32; 256];
        for &(i, c) in bins {
            luma[i] = c;
        }
        Histogram {
            r: vec![0; 256],
            g: vec![0; 256],
            b: vec![0; 256],
            luma,
        }
    }

    fn ids(v: &[Note]) -> Vec<&str> {
        v.iter().map(|n| n.id.as_str()).collect()
    }

    fn face(main: bool, eyes_closed: bool, soft: bool) -> FaceNote {
        FaceNote {
            bbox: [0.0; 4],
            main,
            sharpness: None,
            ear: None,
            eyes_closed,
            soft,
        }
    }

    fn sugg(tag: &str, basis: &str, faces: Vec<FaceNote>) -> Suggestion {
        Suggestion {
            tag: tag.into(),
            basis: basis.into(),
            faces,
            ..Default::default()
        }
    }

    #[test]
    fn histogram_cases() {
        let e = |h| ids(&exposure_notes(&h, None, 0.0)).join(",");
        assert_eq!(
            e(hist(&[(0, 100)])),
            "notes.shadows_clipped,notes.dark_photo"
        );
        assert_eq!(
            e(hist(&[(255, 100)])),
            "notes.highlights_clipped,notes.bright_photo"
        );
        assert_eq!(e(hist(&[(128, 100)])), "");
        assert_eq!(e(hist(&[(40, 100)])), "notes.dark_photo");
        assert_eq!(e(hist(&[])), "");
    }

    #[test]
    fn clip_threshold_is_half_a_percent() {
        let at = exposure_notes(&hist(&[(255, 1), (128, 199)]), None, 0.0);
        assert!(at.is_empty());
        let over = exposure_notes(&hist(&[(255, 2), (128, 198)]), None, 0.0);
        assert_eq!(ids(&over), ["notes.highlights_clipped"]);
    }

    #[test]
    fn iso_noise() {
        let h = hist(&[(128, 10)]);
        assert_eq!(
            ids(&exposure_notes(&h, Some(3200), 0.0)),
            ["notes.high_iso_noise"]
        );
        assert!(exposure_notes(&h, Some(3200), 10.0).is_empty());
        assert!(exposure_notes(&h, None, 0.0).is_empty());
    }

    #[test]
    fn eyes_soft_replaces_subject_soft_and_slow_shutter() {
        let s = sugg("blurry", "faces", vec![face(true, false, true)]);
        assert_eq!(ids(&focus_notes(&s, None, None)), ["notes.eyes_soft"]);
        assert_eq!(
            ids(&focus_notes(&s, Some(1.0 / 30.0), Some(85.0))),
            ["notes.eyes_soft", "notes.slow_shutter"]
        );
        assert_eq!(
            ids(&focus_notes(&s, Some(1.0 / 250.0), Some(85.0))),
            ["notes.eyes_soft"]
        );
    }

    #[test]
    fn tags() {
        let closed = focus_notes(&sugg("eyes_closed", "faces", vec![]), None, None);
        assert!(ids(&closed).contains(&"notes.eyes_closed"));
        let whole = focus_notes(&sugg("blurry", "whole_image", vec![]), None, None);
        assert_eq!(ids(&whole), ["notes.photo_soft"]);
        let subj = focus_notes(&sugg("blurry", "animals", vec![]), None, None);
        assert_eq!(ids(&subj), ["notes.subject_soft"]);
        let softer = focus_notes(&sugg("softer", "faces", vec![]), None, None);
        assert_eq!(ids(&softer), ["notes.softer_than_burst"]);
        assert!(focus_notes(&sugg("ok", "faces", vec![]), None, None).is_empty());
        // Sharp photo, slow shutter: no motion-blur hint without a soft note.
        let ok = sugg("ok", "faces", vec![]);
        assert!(focus_notes(&ok, Some(1.0), Some(85.0)).is_empty());
    }

    #[test]
    fn table_is_well_formed() {
        for (id, _, text, _) in NOTES {
            assert!(id.starts_with("notes."), "{id}");
            assert!(!text.is_empty(), "{id}");
            assert_eq!(note(id).text, *text);
        }
    }

    #[test]
    fn worst_cases() {
        assert_eq!(worst(&[]), None);
        assert_eq!(worst(&[note("notes.slow_shutter")]), Some(Severity::Info));
        assert_eq!(
            worst(&[note("notes.slow_shutter"), note("notes.dark_photo")]),
            Some(Severity::Warn)
        );
    }
}
