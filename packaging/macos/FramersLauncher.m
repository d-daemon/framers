#import <AppKit/AppKit.h>

@interface FramersLauncher : NSObject <NSApplicationDelegate>
@property(nonatomic, strong) NSTask *process;
@end

@implementation FramersLauncher

- (void)showError:(NSString *)message {
    NSAlert *alert = [[NSAlert alloc] init];
    alert.messageText = @"Framers";
    alert.informativeText = message;
    alert.alertStyle = NSAlertStyleWarning;
    [alert runModal];
    [NSApp terminate:nil];
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    NSURL *launcher = [[NSBundle mainBundle] URLForResource:@"framers-launcher" withExtension:nil];
    if (launcher == nil) {
        [self showError:@"The Framers launcher is missing from the application bundle."];
        return;
    }

    NSMutableArray<NSString *> *arguments = [NSMutableArray array];
    for (NSString *argument in [[NSProcessInfo processInfo].arguments subarrayWithRange:
                                NSMakeRange(1, [NSProcessInfo processInfo].arguments.count - 1)]) {
        if (![argument hasPrefix:@"-psn_"]) {
            [arguments addObject:argument];
        }
    }
    self.process = [[NSTask alloc] init];
    self.process.executableURL = launcher;
    self.process.arguments = arguments;
    __weak FramersLauncher *weakSelf = self;
    self.process.terminationHandler = ^(NSTask *task) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (task.terminationStatus != 0) {
                [weakSelf showError:@"Could not start or monitor the Framers terminal session."];
            } else {
                [NSApp terminate:nil];
            }
        });
    };
    NSError *error = nil;
    if (![self.process launchAndReturnError:&error]) {
        [self showError:[NSString stringWithFormat:@"Could not start the Framers launcher: %@",
                         error.localizedDescription]];
    }
}

- (void)applicationWillTerminate:(NSNotification *)notification {
    if (self.process.isRunning) {
        [self.process terminate];
    }
}

@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        __attribute__((objc_precise_lifetime)) FramersLauncher *delegate = [[FramersLauncher alloc] init];
        app.delegate = delegate;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        [app run];
    }
    return 0;
}
