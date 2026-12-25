// SPDX-License-Identifier: GPL-3.0-or-later
// The undo list of the crop tool and of the ratings. `#expect` cannot call a mutating member, so each call is bound first.
import Testing

@testable import RawflowKit

@Test
func undo_stack_steps_back_and_forth_and_a_new_step_ends_redo() {
    var stack = UndoStack<Int>(limit: 3)
    let none = (stack.undo(), stack.redo())
    #expect(none.0 == nil && none.1 == nil && !stack.canUndo && !stack.canRedo)
    for n in 1...4 { stack.add(n) }
    #expect(stack.done == [2, 3, 4])  // the oldest went
    let (a, b) = (stack.undo(), stack.undo())
    #expect(a == 4 && b == 3 && stack.canUndo && stack.canRedo)
    let again = stack.redo()
    #expect(again == 3 && stack.done == [2, 3] && stack.undone == [4])
    stack.amend(30)
    #expect(stack.done == [2, 30] && !stack.canRedo)
    stack.clear()
    #expect(!stack.canUndo && !stack.canRedo)
}
