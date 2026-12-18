import Foundation
import UIKit
import UserNotifications
import ZhermexCore

final class ZhermexAppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
  ) -> Bool {
    UNUserNotificationCenter.current().delegate = self
    return true
  }

  func application(
    _ application: UIApplication,
    didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    PushNotificationManager.shared.handleDeviceToken(deviceToken)
  }

  func application(
    _ application: UIApplication,
    didFailToRegisterForRemoteNotificationsWithError error: Error
  ) {
    PushNotificationManager.shared.handleRegistrationError(error)
  }

  // Use the synchronous completionHandler signatures so UIKit's completion block
  // runs on the caller's main thread instead of a Swift Concurrency background thread.
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    completionHandler([.banner, .list, .sound])
  }

  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    if let rawUrl = ApnsHelpers.extractDeepLinkURL(
      from: response.notification.request.content.userInfo
    ) {
      ZhermexDeepLinkDispatcher.dispatch(urlString: rawUrl)
    }
    completionHandler()
  }
}
