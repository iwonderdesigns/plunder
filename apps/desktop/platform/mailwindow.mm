#include "mailwindow.h"
#import <AppKit/AppKit.h>
#include <QPlatformSurfaceEvent>

namespace {
NSView *content(QQuickWindow *window) {
  return (__bridge NSView *)(void *)window->winId();
}

void configure(QQuickWindow *window) {
  NSWindow *native = content(window).window;
  native.titleVisibility = NSWindowTitleHidden;
  native.titlebarAppearsTransparent = YES;
  if (@available(macOS 11, *)) {
    native.toolbarStyle = NSWindowToolbarStyleUnified;
    native.titlebarSeparatorStyle = NSTitlebarSeparatorStyleNone;
  }
  // An empty toolbar lets AppKit position its own buttons. All mail
  // controls remain in the single Quick row underneath it.
  NSToolbar *toolbar = [[NSToolbar alloc] initWithIdentifier:@"PlunderMail"];
  native.toolbar = toolbar;
}

void measure(QQuickWindow *window) {
  if (!window->handle())
    return;
  NSView *view = content(window);
  NSRect buttons = NSZeroRect;
  for (auto type :
       {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton}) {
    NSButton *button = [view.window standardWindowButton:type];
    if (button && !button.hiddenOrHasHiddenAncestor)
      buttons = NSUnionRect(buttons, [view convertRect:button.bounds
                                              fromView:button]);
  }
  const bool right = NSMidX(buttons) > NSWidth(view.bounds) / 2;
  const auto clearance =
      right ? NSWidth(view.bounds) - NSMinX(buttons) : NSMaxX(buttons);
  window->setProperty("buttonsRight", right);
  window->setProperty("buttonClearance", qCeil(clearance));
  // Keep the 56-point header even if the OS uses a more compact toolbar.
  const auto center =
      view.flipped ? NSMidY(buttons) : NSHeight(view.bounds) - NSMidY(buttons);
  window->setProperty(
      "headerShift",
      NSIsEmptyRect(buttons) ? 0 : qBound(0, qRound(56 - 2 * center), 18));
}
} // namespace

bool MailWindow::prepare(QQuickWindow *window) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
  const auto original = window->flags();
  window->setFlags(original | Qt::ExpandedClientAreaHint |
                   Qt::NoTitleBarBackgroundHint);
  if (!content(window).window) {
    window->setFlags(original);
    return false;
  }
  configure(window);
  measure(window);
  connect(window, &QWindow::safeAreaMarginsChanged, window,
          [window] { measure(window); });
  window->installEventFilter(this);
  return true;
#else
  Q_UNUSED(window);
  return false;
#endif
}

bool MailWindow::eventFilter(QObject *watched, QEvent *event) {
  auto *window = static_cast<QQuickWindow *>(watched);
  if (event->type() == QEvent::PlatformSurface &&
      static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType() ==
          QPlatformSurfaceEvent::SurfaceCreated) {
    configure(window);
    measure(window);
  } else if (event->type() == QEvent::Expose ||
             event->type() == QEvent::WindowStateChange) {
    if (window->isExposed())
      measure(window);
  }
  return false;
}

void MailWindow::doubleClick(QQuickWindow *window) {
  NSWindow *native = content(window).window;
  NSString *action = [NSUserDefaults.standardUserDefaults
      stringForKey:@"AppleActionOnDoubleClick"];
  if ([action isEqualToString:@"Minimize"])
    [native performMiniaturize:nil];
  else if (![action isEqualToString:@"None"])
    [native performZoom:nil];
}
