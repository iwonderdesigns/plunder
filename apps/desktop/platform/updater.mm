#import <Sparkle/Sparkle.h>
#include "updater.h"
#include <QVariant>

@interface PlunderUpdateDelegate : NSObject <SPUUpdaterDelegate> {
@public
  QPointer<QObject> window;
  QPointer<Updater> owner;
}
@end

@implementation PlunderUpdateDelegate
- (BOOL)updaterShouldRelaunchApplication:(SPUUpdater *)updater {
  // A check can finish long after the user started composing. Wait for a
  // normal quit in that case. The next launch uses the guarded IPC handoff.
  return window && window->property("canRestartForUpdate").toBool();
}
- (void)observeValueForKeyPath:(NSString *)keyPath ofObject:(id)object
                        change:(NSDictionary *)change context:(void *)context {
  if (owner) emit owner->changed();
}
@end

struct Updater::State {
  PlunderUpdateDelegate *delegate = [PlunderUpdateDelegate new];
  SPUStandardUpdaterController *controller = nil;
  NSArray *keys = @[@"canCheckForUpdates", @"automaticallyChecksForUpdates",
                    @"automaticallyDownloadsUpdates"];
};

Updater::Updater(QObject *window) : QObject(window), state(new State) {
  state->delegate->window = window;
  state->delegate->owner = this;
  // Load only the embedded framework. Build-tree and test executables do
  // not need an additional runtime search path or an updater installation.
  NSString *path = [NSBundle.mainBundle.privateFrameworksPath
      stringByAppendingPathComponent:@"Sparkle.framework"];
  if (![[NSBundle bundleWithPath:path] load]) return;
  Class controller = NSClassFromString(@"SPUStandardUpdaterController");
  state->controller = [[controller alloc] initWithUpdaterDelegate:state->delegate
                                              userDriverDelegate:nil];
  for (NSString *key in state->keys)
    [state->controller.updater addObserver:state->delegate forKeyPath:key options:0 context:nil];
}

Updater::~Updater() {
  for (NSString *key in state->keys)
    [state->controller.updater removeObserver:state->delegate forKeyPath:key];
  delete state;
}
bool Updater::loaded() const { return state->controller != nil; }
bool Updater::automatic() const { return state->controller.updater.automaticallyChecksForUpdates; }
bool Updater::downloads() const { return state->controller.updater.automaticallyDownloadsUpdates; }
bool Updater::ready() const { return state->controller.updater.canCheckForUpdates; }
void Updater::setAutomatic(bool value) { state->controller.updater.automaticallyChecksForUpdates = value; }
void Updater::setDownloads(bool value) { state->controller.updater.automaticallyDownloadsUpdates = value; }
void Updater::check() {
  if (ready()) [state->controller checkForUpdates:nil];
}
