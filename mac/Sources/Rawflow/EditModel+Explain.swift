// SPDX-License-Identifier: GPL-3.0-or-later
// The "?" explain popover.
import CoreGraphics
import RawflowKit
import enum RawflowProtocol.HslTab
import struct RawflowProtocol.ExplainPlan
import struct RawflowProtocol.ExplainPlanReq
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PreviewExplainPairReq

extension EditModel {
    // MARK: "?" explain (Tauri `ExplainPopover.tsx`): the help line, the two documents and the "no change" call are the core's.

    struct Explain {
        let control: PanelControl
        var plan: ExplainPlan?
        /// Two panes, or none (no visible change, or not answered yet).
        var images: [CGImage] = []
        var same = false
        var failure: String?
        /// An ask is waiting, in flight or to be repeated: the captions say "updating".
        var busy = true
    }

    /// Black and white leaves only Luminance; the tab chosen before comes back with colour.
    var hslTabId: String {
        get { blackAndWhite ? HslTab.l.rawValue : hslTab.rawValue }
        set { hslTab = HslTab(rawValue: newValue) ?? .h }
    }

    var learningMode: Bool { app.learningMode }

    /// The panel menu's "Learning mode": the setting is written as the Library view writes it.
    func setLearningMode(_ on: Bool) {
        Task {
            if let message = await app.setLearningMode(on) {
                banner = message
                announce(message)
            } else if !on {
                explainClose()
            }
        }
    }

    private func explainTab(_ control: PanelControl) -> HslTab { control.id == "basic.hsl" ? HslTab(rawValue: hslTabId) ?? .h : .h }

    /// The popover opens (or the HSL tab changed under it): the plan's text first, then the first ask at once.
    func explainOpen(_ control: PanelControl) {
        guard disabled == nil, let client else { return }
        let token = explainAsk.open(control.id)
        explain = Explain(control: control)
        let req = ExplainPlanReq(control: control.id, docJson: doc.text(), tab: explainTab(control))
        Task {
            do {
                let plan = try await client.editExplainPlan(req)
                guard explainAsk.isCurrent(token) else { return }
                explain?.plan = plan
                explainPump()
            } catch {
                guard explainAsk.isCurrent(token) else { return }
                explainAsk.close()
                explain?.failure = AppModel.errorText(error)
                explain?.busy = false
            }
        }
    }

    /// The popover closes; with `id`, only when it is that control's (a closing popover must not close the next one).
    func explainClose(_ id: String? = nil) {
        if let id, explain?.control.id != id { return }
        explainAsk.close()
        explainTimer?.cancel()
        explain = nil
    }

    /// The document changed while the popover is open: the renders are asked for again after 250 ms of quiet.
    func explainDocChanged() {
        explainAsk.changed(at: now())
        explainPump()
    }

    private func explainPump() {
        explainTimer?.cancel()
        guard let explain, explain.plan != nil else { return }
        if let token = explainAsk.next(at: now()) {
            explainSend(token, explain.control)
        } else if let wait = explainAsk.remaining(at: now()) {
            explainTimer = Task {
                try? await Task.sleep(for: .seconds(wait + 0.01))
                if !Task.isCancelled { explainPump() }
            }
        }
        self.explain?.busy = explainAsk.busy
    }

    private func explainSend(_ token: Int, _ control: PanelControl) {
        guard let client, let session else { return explainAsk.close() }
        let (text, tab) = (doc.text(), explainTab(control))
        Task {
            do {
                let result = try await client.previewExplainPair { id in
                    PreviewExplainPairReq(
                        control: control.id, docJson: text, requestId: id, session: session, tab: tab)
                }
                // One admit for the reply, on its first frame: the frames of a reply share a request id.
                if explainAsk.done(token), self.session == session, let copied = result.frames,
                    let first = copied.frames.first,
                    explainLanes.admit(session: first.session, kind: first.kind, requestId: first.requestId)
                {
                    let images = copied.frames.compactMap { Self.image(copied, $0) }
                    if images.count == copied.frames.count, images.count <= 2 {
                        explain?.images = images.count == 2 ? images : []
                        explain?.same = images.count == 1  // one frame: no visible change
                        explain?.failure = nil
                    }
                }
            } catch ServeError.ipc(let err) where err.code == .ePreviewSuperseded {
                _ = explainAsk.superseded(token, at: now())  // still updating: asked again after the quiet
            } catch {
                if explainAsk.done(token) { explain?.failure = AppModel.errorText(error) }
            }
            explainPump()
        }
    }
}
