internal import NitroModules
internal import NitroUIRenderer
internal import SwiftUI
internal import ThinkingOrbsKit
internal import UIKit

/// UIView hosting the vendored SwiftUI `ThinkingOrb`, updated in place when
/// props change. The hosting controller is added to the nearest parent view
/// controller on window attach so its lifecycle behaves.
final class OrbHostView: UIView {
  private(set) var hostingController: UIHostingController<AnyView>?

  var rootView: AnyView? {
    didSet {
      if let rootView {
        if let hostingController {
          hostingController.rootView = rootView
        } else {
          let controller = UIHostingController(rootView: rootView)
          controller.view.backgroundColor = .clear
          addSubview(controller.view)
          controller.view.translatesAutoresizingMaskIntoConstraints = false
          NSLayoutConstraint.activate([
            controller.view.leadingAnchor.constraint(equalTo: leadingAnchor),
            controller.view.trailingAnchor.constraint(equalTo: trailingAnchor),
            controller.view.topAnchor.constraint(equalTo: topAnchor),
            controller.view.bottomAnchor.constraint(equalTo: bottomAnchor),
          ])
          hostingController = controller
          if let parent = findViewController() {
            parent.addChild(controller)
            controller.didMove(toParent: parent)
          }
        }
      } else if let hostingController {
        hostingController.willMove(toParent: nil)
        hostingController.view.removeFromSuperview()
        hostingController.removeFromParent()
        self.hostingController = nil
      }
    }
  }

  private func findViewController() -> UIViewController? {
    var responder: UIResponder? = next
    while let current = responder {
      if let controller = current as? UIViewController { return controller }
      responder = current.next
    }
    return nil
  }

  override var intrinsicContentSize: CGSize {
    CGSize(width: bounds.width, height: bounds.height)
  }
}

final class HybridThinkingOrb: HybridThinkingOrbSpec {
  // A leaf view: the renderer may still call the children contract with no-ops.
  typealias AllowedChildrenType = Never

  let view = OrbHostView()
  let layoutNode = LayoutNode()
  var parentReference: (any HybridViewSpec)?
  var gestureRecognizers: [any HybridGestureRecognizerSpec] = []

  var state: String {
    didSet {
      guard state != oldValue else { return }
      rebuild()
    }
  }
  var theme: String {
    didSet {
      guard theme != oldValue else { return }
      rebuild()
    }
  }
  var speed: Double {
    didSet {
      guard speed != oldValue else { return }
      rebuild()
    }
  }
  var paused: Bool {
    didSet {
      guard paused != oldValue else { return }
      rebuild()
    }
  }
  var size: Double {
    didSet {
      guard size != oldValue else { return }
      rebuild()
    }
  }

  override init() throws {
    state = "working"
    theme = "auto"
    speed = 1
    paused = false
    size = 20
    try super.init()
    rebuild()
  }

  private func rebuild() {
    let orbState = OrbState(rawValue: state) ?? .working
    let orbTheme: OrbTheme = switch theme {
    case "dark": .dark
    case "light": .light
    default: .auto
    }
    let preset: OrbSize = size >= 40 ? .px64 : .px20
    let orb = ThinkingOrb(
      state: orbState,
      size: preset,
      theme: orbTheme,
      speed: speed,
      paused: paused,
      displaySize: size.isFinite && size > 0 ? size : nil
    )
    view.rootView = AnyView(orb)
    view.invalidateIntrinsicContentSize()
  }

  func appendChild(child: any HybridViewSpec) throws {}
  func insertBefore(child: any HybridViewSpec, beforeChild: any HybridViewSpec) throws {}
  func removeChild(child: any HybridViewSpec) throws {}

  func setFrame(frame: Frame) throws {
    view.bounds.size = CGSize(width: frame.width, height: frame.height)
    view.center = CGPoint(
      x: frame.x + frame.width / 2,
      y: frame.y + frame.height / 2
    )
    view.invalidateIntrinsicContentSize()
  }
}
