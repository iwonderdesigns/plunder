#import <UserNotifications/UserNotifications.h>
#include <QObject>
#include <cstdlib>
#include <utility>
#include <QPointer>
#include <QList>
#include <QVariant>

static void registerCategory(UNUserNotificationCenter *center) {
  UNNotificationCategory *mail = [UNNotificationCategory categoryWithIdentifier:@"plunder.mail"
      actions:@[] intentIdentifiers:@[] options:UNNotificationCategoryOptionCustomDismissAction];
  [center setNotificationCategories:[NSSet setWithObject:mail]];
}

// Run only at plunderd's request. Notification Center associates submissions
// and clicks with the app bundle. No QApplication, tray or mailbox is started.
int submitNotification() {
  @autoreleasepool {
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    registerCategory(center);
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
         completionHandler:^(BOOL granted, NSError *error) {
      if (!granted || error) exit(1);
      // Ask for the preview only after the user finishes any permission prompt.
      [NSFileHandle.fileHandleWithStandardOutput writeData:[@"1" dataUsingEncoding:NSUTF8StringEncoding]];
      NSData *data = [NSFileHandle.fileHandleWithStandardInput readDataToEndOfFile];
      NSArray *lines = [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr];
      if (![lines isKindOfClass:NSArray.class] || lines.count != 3) exit(1);
      for (id line in lines)
        if (![line isKindOfClass:NSString.class]) exit(1);
      UNMutableNotificationContent *content = [UNMutableNotificationContent new];
      content.categoryIdentifier = @"plunder.mail";
      content.title = lines[0];
      content.body = lines[1];
      UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:lines[2]
                                            content:content trigger:nil];
      [center addNotificationRequest:request withCompletionHandler:^(NSError *failure) {
        exit(failure ? 1 : 0);
      }];
    }];
    dispatch_main();
  }
}

@interface PlunderNotifications : NSObject <UNUserNotificationCenterDelegate>
@end

static QPointer<QObject> mailWindow;
struct Response {
  QString token;
  bool dismissed;
};
static QList<Response> pending;

static void routeResponses() {
  if (!mailWindow) return;
  for (const auto &response : std::as_const(pending))
    QMetaObject::invokeMethod(mailWindow.data(), "notificationResponse", Qt::QueuedConnection,
                              Q_ARG(QVariant, response.token), Q_ARG(QVariant, response.dismissed));
  pending.clear();
}

@implementation PlunderNotifications
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))done {
  if (@available(macOS 11.0, *))
    done(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList);
  else
    done(UNNotificationPresentationOptionAlert);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center
didReceiveNotificationResponse:(UNNotificationResponse *)response
         withCompletionHandler:(void (^)(void))done {
  dispatch_async(dispatch_get_main_queue(), ^{
    const bool dismissed = [response.actionIdentifier isEqualToString:UNNotificationDismissActionIdentifier];
    if (dismissed || [response.actionIdentifier isEqualToString:UNNotificationDefaultActionIdentifier]) {
      pending.append(Response{QString::fromNSString(response.notification.request.identifier), dismissed});
      routeResponses();
    }
    done();
  });
}
@end

void installNotifications() {
  @autoreleasepool {
    static PlunderNotifications *delegate = [PlunderNotifications new];
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    center.delegate = delegate;
    registerCategory(center);
  }
}

void attachNotifications(QObject *window) {
  mailWindow = window;
  routeResponses();
}
