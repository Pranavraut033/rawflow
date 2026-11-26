// ponytail: no commands yet. The UI reads fixtures; the `rawflow --json` sidecar comes later (see PLAN.md).
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Runtime};

const STEPS: [&str; 6] = ["Import", "Cull", "Back up", "Edit", "Export", "Free SD card"];
const APPEARANCES: [(&str, &str); 4] =
    [("system", "System"), ("light", "Light"), ("dark", "Dark"), ("high-contrast", "High Contrast")];

/// Native menu, laid out per platform. Custom items emit `menu` with their id
/// (`undo`, `step:N`, `appearance:X`), handled in +page.svelte.
/// Accelerators use CmdOrCtrl: ⌘ on macOS, Ctrl on Windows/Linux.
fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let undo = MenuItemBuilder::with_id("undo", "Undo").accelerator("CmdOrCtrl+Z").build(app)?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .item(&undo)
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    let mut appearance = SubmenuBuilder::new(app, "Appearance");
    for (id, label) in APPEARANCES {
        appearance = appearance.text(format!("appearance:{id}"), label);
    }
    let mut view = SubmenuBuilder::new(app, "View");
    for (i, step) in STEPS.iter().enumerate() {
        let item = MenuItemBuilder::with_id(format!("step:{i}"), *step)
            .accelerator(format!("CmdOrCtrl+{}", i + 1))
            .build(app)?;
        view = view.item(&item);
    }
    let view = view.separator().item(&appearance.build()?).separator().fullscreen().build()?;

    let window = SubmenuBuilder::new(app, "Window").minimize().maximize().separator().close_window().build()?;

    #[cfg(target_os = "macos")]
    {
        // macOS: the first submenu is the app menu (About, Services, Hide ⌘H, Quit ⌘Q).
        let app_menu = SubmenuBuilder::new(app, "rawflow")
            .about(None)
            .separator()
            .services()
            .separator()
            .hide()
            .hide_others()
            .show_all()
            .separator()
            .quit()
            .build()?;
        MenuBuilder::new(app).items(&[&app_menu, &edit, &view, &window]).build()
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Windows / Linux: Exit in File, About in Help.
        let exit = MenuItemBuilder::with_id("quit", "Exit").accelerator("Alt+F4").build(app)?;
        let file = SubmenuBuilder::new(app, "File").item(&exit).build()?;
        let help = SubmenuBuilder::new(app, "Help").about(None).build()?;
        MenuBuilder::new(app).items(&[&file, &edit, &view, &window, &help]).build()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .menu(menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "quit" => app.exit(0),
            id => {
                let _ = app.emit("menu", id);
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
