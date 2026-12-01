import AppKit
import CoreGraphics
import Foundation

// Send physical key strokes to the isolated test window. Example: <pid> focus -> editable text.
guard CommandLine.arguments.count == 3, let pid = Int32(CommandLine.arguments[1]) else { exit(2) }
let letters: [Character: CGKeyCode] = ["f": 3, "o": 31, "c": 8, "u": 32, "s": 1]
guard let app = NSRunningApplication(processIdentifier: pid) else { exit(2) }
app.activate(options: [])
Thread.sleep(forTimeInterval: 0.25)
let source = CGEventSource(stateID: .privateState)
for letter in CommandLine.arguments[2] {
    guard let code = letters[letter] else { exit(2) }
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down) else { exit(1) }
        event.postToPid(pid)
        Thread.sleep(forTimeInterval: 0.05)
    }
}
