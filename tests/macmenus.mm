#include <QString>
#import <AppKit/AppKit.h>

// Exercise the menu installed in AppKit, including its Command equivalent.
bool invokeMacMenuItem(const QString &title, const QString &key) {
  // AppKit supplies localized titles for the application menu roles.
  for (NSMenuItem *top in NSApp.mainMenu.itemArray) {
    if (title.isEmpty() && top != NSApp.mainMenu.itemArray.firstObject)
      break;
    NSMenu *menu = top.submenu;
    [menu update];
    for (NSMenuItem *item in menu.itemArray) {
      if (!title.isEmpty() && ![item.title isEqualToString:title.toNSString()])
        continue;
      if (![item.keyEquivalent isEqualToString:key.toNSString()] ||
          (!key.isEmpty() && !(item.keyEquivalentModifierMask & NSEventModifierFlagCommand)))
        continue;
      if (!item.enabled)
        return false;
      [menu performActionForItemAtIndex:[menu indexOfItem:item]];
      return true;
    }
  }
  return false;
}

// Post only to the process-local workspace notification center. Never change
// the host's actual power or session state.
void simulateWorkspaceChange(bool sleep) {
  auto name = sleep ? NSWorkspaceWillSleepNotification
                    : NSWorkspaceSessionDidResignActiveNotification;
  [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:name object:nil];
}
