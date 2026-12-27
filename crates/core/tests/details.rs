// SPDX-License-Identifier: GPL-3.0-or-later
//! The Details text of one original (S10 Edit view): fixed `important` rows, sorted `all`.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::details::details;

fn tmp_png() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rawflow-details-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    temp::remove_at_end(&dir);
    let p = dir.join("tiny.png");
    image::RgbImage::new(8, 4).save(&p).unwrap();
    p
}

#[test]
fn details_of_a_png() {
    let p = tmp_png();
    let d = details(&p, Some("abc123")).unwrap();
    let get = |l: &str| {
        d.important
            .iter()
            .find(|r| r.label == l)
            .map(|r| r.value.as_str())
    };
    assert_eq!(get("File name"), Some("tiny.png"));
    assert_eq!(get("Format"), Some("PNG (PNG)"));
    assert_eq!(get("Dimensions"), Some("8 × 4, 0.0 MP"));
    assert_eq!(get("Hash"), Some("abc123"));
    assert!(get("File size").is_some() && get("Path").is_some());
    // The order is fixed: file name first, then format, dimensions; hash last.
    let labels: Vec<&str> = d.important.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(&labels[..3], ["File name", "Format", "Dimensions"]);
    assert_eq!(labels.last(), Some(&"Hash"));
    // `all` is sorted by label and repeats nothing of `important`.
    let all: Vec<&str> = d.all.iter().map(|r| r.label.as_str()).collect();
    let mut sorted = all.clone();
    sorted.sort_unstable();
    assert_eq!(all, sorted);
    assert!(all.contains(&"Orientation") && all.contains(&"File Modified"));
    assert!(all.iter().all(|l| !labels.contains(l)));
    assert!(d.all.iter().all(|r| !r.value.is_empty()));
    // S04-A65: what the file does not record, in order; the RAW-only rows are not claimed for a PNG.
    assert_eq!(
        d.missing,
        [
            "Captured",
            "Camera",
            "Lens",
            "Focal length",
            "Aperture",
            "Shutter",
            "ISO",
            "GPS"
        ]
    );
    // No hash given: no Hash row.
    assert!(details(&p, None)
        .unwrap()
        .important
        .iter()
        .all(|r| r.label != "Hash"));
}

#[test]
fn details_of_a_missing_file() {
    let e = details(&std::env::temp_dir().join("rawflow-details-none.ARW"), None).unwrap_err();
    assert_eq!(e.code(), "E_FILE_UNREADABLE");
}
