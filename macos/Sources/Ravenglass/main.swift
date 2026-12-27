import AppKit

MainActor.assumeIsolated {
    let app = NSApplication.shared
    // A scripted run doesn't take the keyboard from the user.
    app.setActivationPolicy(Script.isOn ? .accessory : .regular)
    app.delegate = AppDelegate.shared
    app.run()
}
