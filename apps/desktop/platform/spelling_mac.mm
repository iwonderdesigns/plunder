#include "draftformats.h"
#include <QPointer>
#import <AppKit/AppKit.h>

bool DraftFormats::spellingAvailable() const { return true; }

void DraftFormats::checkSpelling(const QString &text, int start, int request) {
  if (start < 0 || start >= text.size())
    return emit spellingReady(request, -1, 0, {});
  QPointer<DraftFormats> self(this);
  NSString *source = text.toNSString();
  NSInteger tag = [NSSpellChecker uniqueSpellDocumentTag];
  NSSpellChecker *checker = [NSSpellChecker sharedSpellChecker];
  [checker requestCheckingOfString:source range:NSMakeRange(start, source.length - start)
      types:NSTextCheckingTypeSpelling options:nil inSpellDocumentWithTag:tag
      completionHandler:^(NSInteger, NSArray<NSTextCheckingResult *> *results, NSOrthography *, NSInteger) {
        dispatch_async(dispatch_get_main_queue(), ^{
          int offset = -1, length = 0;
          QStringList guesses;
          if (self) {
            for (NSTextCheckingResult *result in results) {
              NSRange range = result.range;
              if (result.resultType != NSTextCheckingTypeSpelling || range.location < NSUInteger(start)
                  || range.location >= source.length || range.length > source.length - range.location)
                continue;
              offset = int(range.location);
              length = int(range.length);
              for (NSString *word in [checker guessesForWordRange:range inString:source
                                      language:nil inSpellDocumentWithTag:tag]) {
                guesses.append(QString::fromNSString(word));
                if (guesses.size() == 3) break;
              }
              break;
            }
          }
          [checker closeSpellDocumentWithTag:tag];
          if (self) emit self->spellingReady(request, offset, length, guesses);
        });
      }];
}
