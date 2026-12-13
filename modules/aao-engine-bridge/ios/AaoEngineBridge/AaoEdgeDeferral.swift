import ObjectiveC.runtime
import UIKit

/// Forces all UIViewControllers (root, react-native-screens, and modals) to defer system
/// edge gestures so accidental screen taps never wake the Home Indicator during gameplay.
internal enum AaoEdgeDeferral {
  private static let installOnce: Void = {
    #if !os(tvOS)
    let vcClass: AnyClass = UIViewController.self
    let originalSel = #selector(getter: UIViewController.preferredScreenEdgesDeferringSystemGestures)
    let replacementSel = #selector(UIViewController.aao_preferredScreenEdgesDeferringSystemGestures)
    if
      let original = class_getInstanceMethod(vcClass, originalSel),
      let replacement = class_getInstanceMethod(vcClass, replacementSel)
    {
      method_exchangeImplementations(original, replacement)
    }
    #endif
  }()

  static func install() {
    _ = installOnce
    DispatchQueue.main.async {
      for scene in UIApplication.shared.connectedScenes {
        guard let windowScene = scene as? UIWindowScene else { continue }
        for window in windowScene.windows {
          window.rootViewController?.setNeedsUpdateOfScreenEdgesDeferringSystemGestures()
          window.rootViewController?.setNeedsStatusBarAppearanceUpdate()
          window.rootViewController?.setNeedsUpdateOfHomeIndicatorAutoHidden()
        }
      }
    }
  }
}

#if !os(tvOS)
private extension UIViewController {
  @objc func aao_preferredScreenEdgesDeferringSystemGestures() -> UIRectEdge {
    return .all
  }
}
#endif
