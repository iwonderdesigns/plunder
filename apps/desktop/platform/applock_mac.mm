#include "applock.h"
#include "autolock.h"
#include <QPointer>
#import <AppKit/AppKit.h>
#import <LocalAuthentication/LocalAuthentication.h>

void authenticateMac(AppLock::Reply reply) {
  LAContext *context = [[LAContext alloc] init];
  NSString *reason = AppLock::tr("Unlock Plunder").toNSString();
  [context evaluatePolicy:LAPolicyDeviceOwnerAuthentication
          localizedReason:reason
                    reply:^(BOOL success, NSError *) {
                      dispatch_async(dispatch_get_main_queue(), ^{
                        [context invalidate];
                        reply(success);
                      });
                    }];
}

void watchDesktop(AutoLock &policy) {
  auto observe = [&policy](NSNotificationCenter *center, NSString *name, bool sleep) {
    QPointer<AutoLock> target(&policy);
    id token = [center addObserverForName:name object:nil queue:NSOperationQueue.mainQueue
                              usingBlock:^(NSNotification *) {
      if (!target)
        return;
      if (sleep)
        target->sleeping(true);
      else
        target->desktopLocked();
    }];
    QObject::connect(&policy, &QObject::destroyed, [center, token] {
      [center removeObserver:token];
    });
  };
  auto *workspace = NSWorkspace.sharedWorkspace.notificationCenter;
  observe(workspace, NSWorkspaceWillSleepNotification, true);
  observe(workspace, NSWorkspaceSessionDidResignActiveNotification, false);
  observe(NSDistributedNotificationCenter.defaultCenter, @"com.apple.screenIsLocked", false);
}
