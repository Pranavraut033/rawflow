// SPDX-License-Identifier: GPL-3.0-or-later
// Which way the Import page draws photos. shortcut: kept for this run only, until the engine has the setting.
import Observation
import RawflowKit

@MainActor
@Observable
private final class ImportStyleNow {
    static let shared = ImportStyleNow()
    var style = ImportStyle.cupboard
}

extension AppModel {
    var importStyle: ImportStyle {
        get { ImportStyleNow.shared.style }
        set { ImportStyleNow.shared.style = newValue }
    }
}
