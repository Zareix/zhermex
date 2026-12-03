internal import NitroLayout
internal import NitroModules
internal import NitroUIRenderer
internal import UIKit

final class HybridHorizontalScroll: HybridHorizontalScrollSpec {
  typealias AllowedChildrenType = any View

  let view = HorizontalScrollContainerView()
  let layoutNode = LayoutNode()
  var parentReference: (any HybridViewSpec)?
  var gestureRecognizers: [any HybridGestureRecognizerSpec] = []

  var showsHorizontalScrollIndicator: Bool {
    get { view.showsHorizontalScrollIndicator }
    set { view.showsHorizontalScrollIndicator = newValue }
  }

  var contentWidth: Double? {
    didSet {
      guard contentWidth != oldValue else { return }
      if let contentWidth, contentWidth.isFinite, contentWidth > 0 {
        view.explicitContentWidth = CGFloat(contentWidth)
      } else {
        view.explicitContentWidth = nil
      }
    }
  }

  func appendChild(child: any HybridViewSpec) throws {
    let childView = child.view
    view.addSubview(childView)
    view.trackChild(childView)
    child.parentReference = self
  }

  func insertBefore(child: any HybridViewSpec, beforeChild: any HybridViewSpec) throws {
    if child === beforeChild {
      return
    }
    let childView = child.view
    view.insertSubview(childView, belowSubview: beforeChild.view)
    view.trackChild(childView)
    child.parentReference = self
  }

  func removeChild(child: any HybridViewSpec) throws {
    let childView = child.view
    childView.removeFromSuperview()
    view.untrackChild(childView)
    child.parentReference = nil
  }

  func setFrame(frame: Frame) throws {
    view.bounds.size = CGSize(width: frame.width, height: frame.height)
    view.center = CGPoint(
      x: frame.x + frame.width / 2,
      y: frame.y + frame.height / 2
    )
    view.syncContentSize()
  }
}
