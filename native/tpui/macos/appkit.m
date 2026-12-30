#import <AppKit/AppKit.h>
#include <stdint.h>

extern void tpui_menu_key(uint8_t letter);
extern void tpui_open_url(const char *url);

@interface TpuiAppKit : NSObject
@end

@implementation TpuiAppKit

- (void)command:(NSMenuItem *)item {
    const char *key = item.keyEquivalent.UTF8String;
    if (key != NULL && key[0] != '\0') {
        tpui_menu_key((uint8_t)key[0]);
    }
}

- (void)handleGetURL:(NSAppleEventDescriptor *)event
      withReplyEvent:(NSAppleEventDescriptor *)reply {
    (void)reply;
    NSString *url = [event paramDescriptorForKeyword:keyDirectObject].stringValue;
    if (url != nil) {
        tpui_open_url(url.UTF8String);
    }
}

- (NSMenu *)addMenu:(NSString *)title {
    NSMenuItem *item = [NSApp.mainMenu addItemWithTitle:title action:NULL keyEquivalent:@""];
    NSMenu *menu = [[NSMenu alloc] initWithTitle:title];
    item.submenu = menu;
    return menu;
}

- (void)addCommand:(NSString *)title key:(NSString *)key toMenu:(NSMenu *)menu {
    NSMenuItem *item = [menu addItemWithTitle:title action:@selector(command:) keyEquivalent:key];
    item.target = self;
}

- (void)installMenus {
    if (NSApp.mainMenu == nil) {
        return;
    }
    NSMenu *file = [self addMenu:@"File"];
    [self addCommand:@"New Agent" key:@"n" toMenu:file];
    [self addCommand:@"New Agent in Workspace" key:@"t" toMenu:file];

    NSMenu *view = [self addMenu:@"View"];
    [self addCommand:@"Command Palette" key:@"k" toMenu:view];
    [self addCommand:@"Find File" key:@"p" toMenu:view];
    [view addItem:NSMenuItem.separatorItem];
    [self addCommand:@"Toggle Sidebar" key:@"b" toMenu:view];
    [self addCommand:@"Toggle Explorer" key:@"e" toMenu:view];
    [self addCommand:@"Focus Composer" key:@"l" toMenu:view];

    NSMenu *window = [self addMenu:@"Window"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    [window addItemWithTitle:@"Zoom" action:@selector(performZoom:) keyEquivalent:@""];
    NSMenuItem *fullscreen = [window addItemWithTitle:@"Enter Full Screen"
                                               action:@selector(toggleFullScreen:)
                                        keyEquivalent:@"f"];
    fullscreen.keyEquivalentModifierMask = NSEventModifierFlagControl | NSEventModifierFlagCommand;
    NSApp.windowsMenu = window;
}

@end

void tpui_install_appkit_handlers(void) {
    static TpuiAppKit *appKit;
    appKit = [[TpuiAppKit alloc] init];
    [NSAppleEventManager.sharedAppleEventManager setEventHandler:appKit
                                                   andSelector:@selector(handleGetURL:withReplyEvent:)
                                                 forEventClass:kInternetEventClass
                                                    andEventID:kAEGetURL];
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidFinishLaunchingNotification
                                                    object:nil
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(NSNotification *notification) {
        (void)notification;
        dispatch_async(dispatch_get_main_queue(), ^{
            [appKit installMenus];
        });
    }];
}
