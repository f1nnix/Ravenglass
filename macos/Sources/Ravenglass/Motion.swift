// How things move: the look's times and curves for layers. The model is in
// its new state at once; the animations are added to it and add up, so an
// interrupted movement goes on from where it is.

import AppKit
import Islands
import QuartzCore

@MainActor enum Motion {
    /// Whether places change by a movement. Without it the result is the same,
    /// at once.
    static var isOn: Bool {
        switch Settings.movement {
        case .always: true
        case .system: !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        case .off: false
        }
    }

    /// Less motion in the system is about places: what comes and goes still fades.
    static var fades: Bool { Settings.movement != .off }

    /// Changes layers without the animations they would make themselves.
    static func still(_ body: () -> Void) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        body()
        CATransaction.commit()
    }

    /// Lets the layer come from `delta` away to where it already is.
    static func move(_ layer: CALayer, _ key: String = "position.y", from delta: CGFloat, done: (() -> Void)? = nil) {
        guard isOn, abs(delta) > 0.25 else { done?(); return }
        let a = CASpringAnimation(perceptualDuration: Island.Motion.move, bounce: 0)
        a.keyPath = key
        a.isAdditive = true
        (a.fromValue, a.toValue) = (delta, 0)
        a.duration = a.settlingDuration
        add(a, to: layer, done)
    }

    /// Lets a view slide `delta` away from where it is. Then `done`: it is back
    /// in its place, and is to be hidden.
    static func leave(_ layer: CALayer, _ key: String, by delta: CGFloat, done: @escaping () -> Void) {
        guard isOn else { return done() }
        let a = CASpringAnimation(perceptualDuration: Island.Motion.move, bounce: 0)
        a.keyPath = key
        a.isAdditive = true
        (a.fromValue, a.toValue) = (0, delta)
        (a.duration, a.fillMode, a.isRemovedOnCompletion) = (a.settlingDuration, .forwards, false)
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated {
            done()
            layer.removeAnimation(forKey: "leave")
        } }
        layer.add(a, forKey: "leave")
        CATransaction.commit()
    }

    /// It is wanted again: how far it has gone, if it was on its way.
    static func stay(_ layer: CALayer) -> CGFloat? {
        guard layer.animation(forKey: "leave") != nil else { return nil }
        let gone = (layer.presentation()?.position.x ?? layer.position.x) - layer.position.x
        layer.removeAnimation(forKey: "leave")
        return gone
    }

    static func fadeIn(_ layer: CALayer, _ time: Double = Island.Motion.appear) {
        guard fades else { return }
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = 0
        (a.duration, a.timingFunction) = (time, CAMediaTimingFunction(name: .easeOut))
        layer.add(a, forKey: "come")
    }

    /// Fades the layer out and takes it away.
    static func remove(_ layer: CALayer, _ time: Double = Island.Motion.fade, done: (() -> Void)? = nil) {
        let end = { layer.removeFromSuperlayer(); done?() }
        guard fades else { end(); return }
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = layer.presentation()?.opacity ?? layer.opacity
        a.toValue = 0
        (a.duration, a.timingFunction) = (time, CAMediaTimingFunction(name: .easeOut))
        still { layer.opacity = 0 }
        add(a, to: layer, end)
    }

    /// Shows or hides a view, with a fade. Until that is over the view isn't
    /// hidden yet, so ask for what is wanted, not for a change.
    static func show(_ view: NSView, _ on: Bool, _ time: Double? = nil) {
        guard let layer = view.layer else { view.isHidden = !on; return }
        if on {
            let was = view.isHidden || layer.opacity == 0
            view.isHidden = false
            still { layer.opacity = 1 }
            if was { fadeIn(layer, time ?? Island.Motion.appear) }
        } else if !view.isHidden, layer.opacity != 0 {
            guard fades else { view.isHidden = true; return }
            let a = CABasicAnimation(keyPath: "opacity")
            (a.fromValue, a.toValue) = (layer.presentation()?.opacity ?? 1, 0)
            a.duration = time ?? Island.Motion.fade
            still { layer.opacity = 0 }
            add(a, to: layer) { if layer.opacity == 0 { view.isHidden = true } }
        }
    }

    private static func add(_ a: CAAnimation, to layer: CALayer, _ done: (() -> Void)?) {
        if let done {
            CATransaction.begin()
            CATransaction.setCompletionBlock { MainActor.assumeIsolated(done) }
            layer.add(a, forKey: nil)
            CATransaction.commit()
        } else {
            layer.add(a, forKey: nil)
        }
    }
}

/// A number on its way to another one by the same spring, frame by frame:
/// for what layers can't animate, a scroll position.
struct Spring {
    private(set) var value: CGFloat
    private(set) var speed: CGFloat = 0
    var target: CGFloat

    init(value: CGFloat, target: CGFloat) { (self.value, self.target) = (value, target) }

    /// Critically damped, as a spring without a bounce is.
    mutating func step(_ dt: CGFloat) {
        let w = 2 * .pi / CGFloat(Island.Motion.move), x = value - target
        let c = speed + w * x, e = exp(-w * dt)
        value = target + (x + c * dt) * e
        speed = (speed - w * c * dt) * e
    }

    var isDone: Bool { abs(value - target) < 0.3 && abs(speed) < 20 }

    /// The way is too long to be seen: begin closer.
    mutating func begin(at v: CGFloat) { value = v }
}
