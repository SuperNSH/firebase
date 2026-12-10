#import "NshFirebaseShim.h"

NSString *_Nullable NSHFBExceptionName(void (NS_NOESCAPE ^work)(void)) {
  @try {
    work();
    return nil;
  } @catch (NSException *exception) {
    return exception.name;
  }
}
