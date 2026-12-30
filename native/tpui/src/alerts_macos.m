#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>
#include <stdbool.h>

extern void tpui_macos_alert_clicked(const char *alert_id);

@interface TpuiNotificationDelegate : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation TpuiNotificationDelegate

- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions options))completionHandler {
    (void)center;
    (void)notification;
    completionHandler(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionSound);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center
didReceiveNotificationResponse:(UNNotificationResponse *)response
         withCompletionHandler:(void (^)(void))completionHandler {
    (void)center;
    NSString *identifier = response.notification.request.identifier;
    if (identifier != nil && identifier.length > 0) {
        const char *utf8 = [identifier UTF8String];
        if (utf8 != NULL) {
            tpui_macos_alert_clicked(utf8);
        }
    }
    completionHandler();
}

@end

static bool tpui_is_app_bundle(void) {
    NSBundle *bundle = [NSBundle mainBundle];
    if (bundle == nil) {
        return false;
    }
    NSString *bundleId = [bundle bundleIdentifier];
    NSString *bundlePath = [bundle bundlePath];
    return bundleId != nil && bundleId.length > 0 && [bundlePath hasSuffix:@".app"];
}

static TpuiNotificationDelegate *tpui_notification_delegate(void) {
    static TpuiNotificationDelegate *delegate = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        delegate = [[TpuiNotificationDelegate alloc] init];
    });
    return delegate;
}

static UNUserNotificationCenter *tpui_notification_center(void) {
    UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
    static dispatch_once_t setupToken;
    dispatch_once(&setupToken, ^{
        center.delegate = tpui_notification_delegate();
        [center requestAuthorizationWithOptions:(UNAuthorizationOptionAlert | UNAuthorizationOptionSound)
                              completionHandler:^(BOOL granted, NSError *error) {
            (void)granted;
            (void)error;
        }];
    });
    return center;
}

bool tpui_macos_notify_native(
    const char *alert_id,
    const char *title,
    const char *body,
    bool play_sound
) {
    if (alert_id == NULL || title == NULL || body == NULL || !tpui_is_app_bundle()) {
        return false;
    }
    @autoreleasepool {
        @try {
            NSString *idStr = [NSString stringWithUTF8String:alert_id];
            NSString *titleStr = [NSString stringWithUTF8String:title];
            NSString *bodyStr = [NSString stringWithUTF8String:body];
            if (idStr == nil || idStr.length == 0 || titleStr == nil || bodyStr == nil) {
                return false;
            }
            UNUserNotificationCenter *center = tpui_notification_center();
            UNMutableNotificationContent *content = [[UNMutableNotificationContent alloc] init];
            content.title = titleStr;
            content.body = bodyStr;
            if (play_sound) {
                content.sound = [UNNotificationSound defaultSound];
            }
            UNNotificationRequest *request =
                [UNNotificationRequest requestWithIdentifier:idStr content:content trigger:nil];
            [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
                (void)error;
            }];
            return true;
        } @catch (NSException *exception) {
            (void)exception;
            return false;
        }
    }
}

void tpui_macos_dismiss_native(const char *alert_id) {
    if (alert_id == NULL || !tpui_is_app_bundle()) {
        return;
    }
    @autoreleasepool {
        @try {
            NSString *idStr = [NSString stringWithUTF8String:alert_id];
            if (idStr == nil || idStr.length == 0) {
                return;
            }
            UNUserNotificationCenter *center = tpui_notification_center();
            NSArray<NSString *> *ids = @[idStr];
            [center removeDeliveredNotificationsWithIdentifiers:ids];
            [center removePendingNotificationRequestsWithIdentifiers:ids];
        } @catch (NSException *exception) {
            (void)exception;
        }
    }
}
