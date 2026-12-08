// SPDX-License-Identifier: GPL-3.0-or-later
// `generate_context!` needs `frontendDist` (`../dist`) to exist. `app/dist/` is git-ignored and produced by
// `npm run build`, so on a fresh checkout (CI) this writes a placeholder `app/dist/index.html` outside the
// source tree proper. It never overwrites a real build. `icons/icon.png` is a checked-in asset, not generated.

fn main() {
    let dist = std::path::Path::new("../dist/index.html");
    if !dist.exists() {
        std::fs::create_dir_all("../dist").expect("create app/dist");
        std::fs::write(
            dist,
            "<!doctype html><title>rawflow</title><p>Run <code>npm run build</code> in app/.</p>\n",
        )
        .expect("write placeholder app/dist/index.html");
    }
    tauri_build::build();
}
