#include "applock.h"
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
