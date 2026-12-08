// SPDX-License-Identifier: GPL-3.0-or-later
//! The native menu bar, built from `app/src/keys.json` (S10 §2.5, orchestrator decision 66). One menu
//! item per row, titled by the row's `menu`. A row with `accelerator: true` registers its first key; a
//! bare-key row shows its keys in the item text and registers nothing (the web layer handles the key).
//! A click sends the `menu { action }` event. `layout` is pure, so the test needs no window.

use crate::jobs::{Emit, Event, MenuAction};
use serde::Deserialize;
use std::sync::Arc;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Wry};

const KEYS_JSON: &str = include_str!("../../src/keys.json");

/// The menus in bar order; one a row names that is not here goes after these.
const ORDER: [&str; 7] = ["rawflow", "File", "Edit", "Photo", "View", "Window", "Help"];

#[derive(Debug, Clone, Deserialize)]
pub struct KeyRow {
    pub action: String,
    pub keys: Vec<String>,
    pub label: String,
    pub menu: String,
    pub accelerator: bool,
}

#[derive(Deserialize)]
struct KeysFile {
    keys: Vec<KeyRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSpec {
    /// The row's action; also the menu item's id.
    pub action: String,
    pub text: String,
    pub accelerator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuSpec {
    pub name: String,
    pub items: Vec<ItemSpec>,
}

pub fn rows() -> Result<Vec<KeyRow>, String> {
    serde_json::from_str::<KeysFile>(KEYS_JSON)
        .map(|f| f.keys)
        .map_err(|e| format!("keys.json: {e}"))
}

/// The keys the platform's standard Edit items own (Undo, Redo, Copy, Paste, Select All): the rows
/// that use them get no accelerator of their own, so a text field handles the key natively and the
/// UI handles it outside text fields (STATE entry 73).
const RESPONDER_KEYS: [&str; 5] = ["Cmd+Z", "Shift+Cmd+Z", "Cmd+C", "Cmd+V", "Cmd+A"];

/// `Cmd+Z` becomes Tauri's `CmdOrCtrl+Z`, `Plus` the key `=` that carries it; other parts keep their names.
pub fn accelerator_of(key: &str) -> String {
    key.split('+')
        .map(|p| match p {
            "Cmd" => "CmdOrCtrl",
            "Plus" => "=",
            p => p,
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn item(row: &KeyRow) -> ItemSpec {
    let accelerator = row
        .accelerator
        .then(|| row.keys.first())
        .flatten()
        .filter(|k| !RESPONDER_KEYS.contains(&k.as_str()))
        .map(|k| accelerator_of(k));
    let text = if accelerator.is_some() {
        row.label.clone()
    } else {
        format!("{} ({})", row.label, row.keys.join(" "))
    };
    ItemSpec {
        action: row.action.clone(),
        text,
        accelerator,
    }
}

/// The menus of `rows`, in bar order, each row as one item in file order.
pub fn layout(rows: &[KeyRow]) -> Vec<MenuSpec> {
    let mut names: Vec<&str> = ORDER.to_vec();
    for r in rows {
        if !names.contains(&r.menu.as_str()) {
            names.push(&r.menu);
        }
    }
    names
        .into_iter()
        .map(|name| MenuSpec {
            name: name.to_string(),
            items: rows.iter().filter(|r| r.menu == name).map(item).collect(),
        })
        .filter(|m| !m.items.is_empty())
        .collect()
}

fn menu_item(app: &AppHandle, spec: &ItemSpec) -> tauri::Result<MenuItem<Wry>> {
    let with = |acc: Option<&str>| MenuItem::with_id(app, &spec.action, &spec.text, true, acc);
    // A key this Tauri version cannot parse still gets its item, without the accelerator.
    with(spec.accelerator.as_deref()).or_else(|e| {
        crate::log::bug(
            "E_INTERNAL",
            &format!("menu accelerator for {} refused: {e}", spec.action),
        );
        with(None)
    })
}

/// The macOS menu bar. The app menu also holds the platform's Hide and Quit; Edit gets the
/// responder-chain items Undo, Redo, Cut, Copy, Paste and Select All, which own those keys
/// (`RESPONDER_KEYS`); Window gets Minimize and Close.
pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let rows = rows().map_err(|e| tauri::Error::Io(std::io::Error::other(e)))?;
    let mut submenus: Vec<Submenu<Wry>> = Vec::new();
    for spec in layout(&rows) {
        let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::new();
        for i in &spec.items {
            items.push(Box::new(menu_item(app, i)?));
        }
        match spec.name.as_str() {
            "rawflow" => {
                items.push(Box::new(PredefinedMenuItem::separator(app)?));
                items.push(Box::new(PredefinedMenuItem::hide(app, None)?));
                items.push(Box::new(PredefinedMenuItem::quit(app, None)?));
            }
            "Edit" => {
                items.push(Box::new(PredefinedMenuItem::separator(app)?));
                items.push(Box::new(PredefinedMenuItem::undo(app, None)?));
                items.push(Box::new(PredefinedMenuItem::redo(app, None)?));
                items.push(Box::new(PredefinedMenuItem::cut(app, None)?));
                items.push(Box::new(PredefinedMenuItem::copy(app, None)?));
                items.push(Box::new(PredefinedMenuItem::paste(app, None)?));
                items.push(Box::new(PredefinedMenuItem::select_all(app, None)?));
            }
            "Window" => {
                items.push(Box::new(PredefinedMenuItem::separator(app)?));
                items.push(Box::new(PredefinedMenuItem::minimize(app, None)?));
                items.push(Box::new(PredefinedMenuItem::close_window(app, None)?));
            }
            _ => {}
        }
        let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|b| &**b).collect();
        submenus.push(Submenu::with_items(app, &spec.name, true, &refs)?);
    }
    let refs: Vec<&dyn IsMenuItem<Wry>> =
        submenus.iter().map(|s| s as &dyn IsMenuItem<Wry>).collect();
    Menu::with_items(app, &refs)
}

/// A click on one of the `keys.json` items is the UI's `menu { action }` event; a predefined item
/// (Hide, Quit, Cut, Minimize, Close) is the platform's and sends nothing.
pub fn clicked(events: &Arc<dyn Emit>, id: &str) {
    if rows().is_ok_and(|r| r.iter().any(|row| row.action == id)) {
        events.emit(Event::Menu(MenuAction {
            action: id.to_string(),
        }));
    }
}
