internal import NitroModules
internal import NitroUIRenderer
internal import SwiftUI
internal import BotAvatarsKit
internal import UIKit

/// UIView hosting the vendored SwiftUI `BotAvatar`, updated in place when
/// props change. Same hosting pattern as OrbHostView in ThinkingOrb.
final class BotAvatarHostView: UIView {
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

final class HybridBotAvatar: HybridBotAvatarSpec {
  typealias AllowedChildrenType = Never

  let view = BotAvatarHostView()
  let layoutNode = LayoutNode()
  var parentReference: (any HybridViewSpec)?
  var gestureRecognizers: [any HybridGestureRecognizerSpec] = []

  var botType: String {
    didSet { rebuild() }
  }
  var state: String {
    didSet { rebuild() }
  }
  var color: String? {
    didSet { rebuild() }
  }
  var shading: String {
    didSet { rebuild() }
  }
  var face: String? {
    didSet { rebuild() }
  }
  var theme: String {
    didSet { rebuild() }
  }
  var speed: Double {
    didSet { rebuild() }
  }
  var paused: Bool {
    didSet { rebuild() }
  }
  var size: Double {
    didSet { rebuild() }
  }

  override init() throws {
    botType = "clover"
    state = "default"
    color = nil
    shading = "fabric"
    face = nil
    theme = "auto"
    speed = 1
    paused = false
    size = 20
    try super.init()
    rebuild()
  }

  private func rebuild() {
    NSLog("[BotAvatar] rebuild type=%@ state=%@ size=%.0f", botType, state, size)
    let avatarType = BotAvatarType(rawValue: botType) ?? .clover
    let avatarState = BotAvatarState(rawValue: state) ?? .default
    // The iOS port predates the web's fabric shading; fall back to plastic.
    let avatarShading: BotAvatarShading =
      shading == "crisp" ? .crisp
      : shading == "smooth" ? .smooth
      : shading == "flat" ? .flat
      : .plastic
    let avatarFace = face == "mouth" ? BotAvatarFace.mouth : BotAvatarFace.eyes
    let colorScheme: ColorScheme? = switch theme {
    case "dark": .dark
    case "light": .light
    default: nil
    }
    let parsedColor = color.flatMap(BotColor.init(_:))
    let pointSize = size.isFinite && size > 0 ? size : 20
    let avatar = BotAvatar(
      type: avatarType,
      face: avatarFace,
      state: avatarState,
      size: pointSize,
      color: parsedColor,
      speed: speed,
      paused: paused,
      shading: avatarShading,
      interactive: false,
      theme: colorScheme
    )
    view.rootView = AnyView(avatar)
    view.invalidateIntrinsicContentSize()
  }

  func appendChild(child: any HybridViewSpec) throws {}
  func insertBefore(child: any HybridViewSpec, beforeChild: any HybridViewSpec) throws {}
  func removeChild(child: any HybridViewSpec) throws {}

  func setFrame(frame: Frame) throws {
    NSLog("[BotAvatar] setFrame %.0fx%.0f @%.0f,%.0f", frame.width, frame.height, frame.x, frame.y)
    view.bounds.size = CGSize(width: frame.width, height: frame.height)
    view.center = CGPoint(
      x: frame.x + frame.width / 2,
      y: frame.y + frame.height / 2
    )
    view.invalidateIntrinsicContentSize()
  }
}
