internal import UIKit

final class HorizontalScrollContainerView: UIScrollView {
  private var trackedChildren: [UIView] = []
  private var childObservations: [ObjectIdentifier: [NSKeyValueObservation]] = [:]

  var explicitContentWidth: CGFloat? {
    didSet {
      guard explicitContentWidth != oldValue else { return }
      syncContentSize()
    }
  }

  override init(frame: CGRect) {
    super.init(frame: frame)
    configure()
  }

  required init?(coder: NSCoder) {
    super.init(coder: coder)
    configure()
  }

  deinit {
    childObservations.removeAll()
  }

  private func configure() {
    showsVerticalScrollIndicator = false
    showsHorizontalScrollIndicator = true
    alwaysBounceVertical = false
    alwaysBounceHorizontal = false
    isDirectionalLockEnabled = true
    contentInsetAdjustmentBehavior = .never
    delaysContentTouches = true
    canCancelContentTouches = true
  }

  func trackChild(_ child: UIView) {
    let id = ObjectIdentifier(child)
    if !trackedChildren.contains(where: { $0 === child }) {
      trackedChildren.append(child)
    }
    if childObservations[id] == nil {
      let boundsObs = child.observe(\.bounds, options: [.new]) { [weak self] _, _ in
        self?.syncContentSize()
      }
      let centerObs = child.observe(\.center, options: [.new]) { [weak self] _, _ in
        self?.syncContentSize()
      }
      childObservations[id] = [boundsObs, centerObs]
    }
    syncContentSize()
    setNeedsLayout()
  }

  func untrackChild(_ child: UIView) {
    let id = ObjectIdentifier(child)
    childObservations.removeValue(forKey: id)
    trackedChildren.removeAll { $0 === child }
    syncContentSize()
    setNeedsLayout()
  }

  private func measureMaxX(in view: UIView, depth: Int) -> CGFloat {
    let rectInSelf = convert(view.bounds, from: view)
    var maxX = rectInSelf.maxX
    if depth > 0 {
      for subview in view.subviews {
        maxX = max(maxX, measureMaxX(in: subview, depth: depth - 1))
      }
    }
    return maxX
  }

  func syncContentSize() {
    var contentWidth = max(bounds.width, explicitContentWidth ?? 0)
    for child in trackedChildren where child.superview === self {
      contentWidth = max(contentWidth, measureMaxX(in: child, depth: 3))
    }
    let target = CGSize(width: ceil(contentWidth), height: bounds.height)
    if contentSize != target {
      contentSize = target
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    syncContentSize()
  }
}
