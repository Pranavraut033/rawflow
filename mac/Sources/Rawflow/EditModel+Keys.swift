// SPDX-License-Identifier: GPL-3.0-or-later
// Key and menu actions.
import RawflowKit

extension EditModel {
    // MARK: Keys and menus (S14 §2.13 item 5)

    /// "Suggest a look": in the Photo menu and the Look tab, without a key.
    static let suggestLook = "edit.suggest_look"

    /// The actions this slice runs; every other `keys.json` row keeps its menu item, disabled.
    static let built = Set(VersionTabs.actions).union([
        "edit.undo", "edit.redo", "photo.prev", "photo.next", "view.before_hold", "view.split", "edit.reset_all",
        "edit.auto", suggestLook, "go.preset_search", "photo.rotate_left", "photo.rotate_right", "tool.wb_picker",
        "tool.crop", KeyRouter.cropConfirm, KeyRouter.cropCancel, "view.zoom_toggle", "view.zoom_in", "view.zoom_out",
        "edit.copy", "edit.paste", "edit.paste_picker", "edit.apply_previous", "select.all", "select.none", "select.extend",
        "tool.retouch", "retouch.size_down", "retouch.size_up", "retouch.show_spots", KeyRouter.retouchDone,
        KeyRouter.retouchCancel, KeyRouter.retouchRemove, "tool.masks", KeyRouter.masksDone, KeyRouter.masksCancel,
        KeyRouter.masksRemove, "view.clipping", "photo.rate", "photo.pick", "photo.reject",
        "photo.unflag",
    ])

    func perform(_ action: String) {
        switch action {
        case "edit.undo": undo()
        case "edit.redo": redo()
        case "photo.prev": step(-1)
        case "photo.next": step(1)
        case "view.before_hold": toggleBefore()
        case "view.split": toggleSplit()
        case "edit.reset_all": resetAll()
        case "edit.auto": autoFix(.all)
        case Self.suggestLook: auto()
        case "edit.copy": copyEdits()
        case "edit.paste": if disabled == nil { app.pasteNow() }
        case "edit.paste_picker": if disabled == nil { app.paste() }
        case "edit.apply_previous": if disabled == nil { app.applyPrevious() }
        case "view.clipping":
            let on = !(clipHighlights || clipShadows)
            (clipHighlights, clipShadows) = (on, on)
        case "go.preset_search":
            openTool(.look)
            searchFocus = true
        case "photo.rotate_left": rotate(-1)
        case "photo.rotate_right": rotate(1)
        case "tool.wb_picker": togglePicking()
        case "tool.crop": toggleCropping()
        case KeyRouter.cropConfirm: confirmCrop()
        case KeyRouter.cropCancel: if level.mode != nil { endLevel() } else { cancelCrop() }
        case "tool.retouch": toggleRetouching()
        case "retouch.size_down", "retouch.size_up":
            guard retouching else { return }
            let up = action == "retouch.size_up"
            setBrush(r: RetouchLayout.step(radius: retouchBrush.r, by: up ? 1 : -1), feather: nil)
        case "retouch.show_spots": if retouching { retouchShown.toggle() }
        case KeyRouter.retouchDone: confirmRetouch()
        case KeyRouter.retouchCancel: cancelRetouch()
        case KeyRouter.retouchRemove: removeSpot()
        case "tool.masks": toggleMasking()
        case KeyRouter.masksDone: confirmMasks()
        case KeyRouter.masksCancel: cancelMasks()
        case KeyRouter.masksRemove: removeMask()
        case "view.zoom_toggle": zoomToggle()
        case "view.zoom_in": zoomIn()
        case "view.zoom_out": zoomOut()
        default:
            if let slot = VersionTabs.slot(action, in: versions?.versions.map(\.slot) ?? []) { openVersion(slot) }
        }
    }
}
