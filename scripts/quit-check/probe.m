// 맥 AppKit이 끝내기 물음(applicationShouldTerminate:)을 어떻게 다루는지 잰다. 앱(src-tauri/src/quit_mac.rs)이 기대는 사실만 본다.
// 사용법: probe <늦게 더하기: late|reset> <답: later-no|later-yes|later-twice|cancel> [menu|wait] [살아 있을 초]
// - 델리게이트를 앉힌 뒤에 메서드를 더해도(class_addMethod) 불리는가. reset이면 델리게이트를 뗐다 다시 앉힌다.
// - 나중에 답하기(NSTerminateLater) 동안 웹뷰의 글월·평가, 실행 고리의 신호·막음, 주 스레드로 넘긴 일이 도는가.
// - 그동안 또 끝내기를 부르면 어떻게 되는가(later-twice). 다른 앱이 보낸 끝내기 요청의 까닭(kAEQuitReason)이 보이는가.
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>

static NSString *mode;
static NSDate *start;
static BOOL waiting = NO;
static int asked = 0, webMessages = 0, sources = 0, gcd = 0, performs = 0, evals = 0, observers = 0;
static NSMutableSet *modes;

static void say(NSString *line) { printf("[%.2f] %s\n", -start.timeIntervalSinceNow, line.UTF8String); fflush(stdout); }

@interface D : NSObject <NSApplicationDelegate, WKScriptMessageHandler>
@property NSWindow *window;
@property WKWebView *web;
@end

static NSString *reason(void) {
    NSAppleEventDescriptor *e = NSAppleEventManager.sharedAppleEventManager.currentAppleEvent;
    if (!e) return @"애플 이벤트 없음";
    NSAppleEventDescriptor *why = [e attributeDescriptorForKeyword:kAEQuitReason], *arg = [e paramDescriptorForKeyword:kAEQuitReason];
    return [NSString stringWithFormat:@"애플 이벤트 %@/%@ 까닭(속성) %@, 까닭(인자) %@", NSFileTypeForHFSTypeCode(e.eventClass), NSFileTypeForHFSTypeCode(e.eventID), why, arg];
}
static void counts(NSString *when) {
    say([NSString stringWithFormat:@"%@: 웹뷰 글월 %d, 평가 답 %d, 고리 신호 %d, GCD %d, performSelector %d, 고리 지켜보기 %d, 갈래 %@", when, webMessages, evals, sources, gcd, performs, observers, [modes.allObjects componentsJoinedByString:@" "]]);
}
static NSUInteger shouldTerminate(D *self, SEL _cmd, NSApplication *app) {
    asked++;
    say([NSString stringWithFormat:@"물음 %d번째 (%@)%@", asked, reason(), waiting ? @" — 기다리는 동안 또 물음" : @""]);
    if (waiting) return NSTerminateCancel;
    if ([mode isEqual:@"cancel"]) return NSTerminateCancel;
    waiting = YES;
    webMessages = evals = sources = gcd = performs = observers = 0;
    [modes removeAllObjects];
    dispatch_async(dispatch_get_global_queue(0, 0), ^{
        for (int i = 0; i < 20; i++) {
            usleep(100000);
            dispatch_async(dispatch_get_main_queue(), ^{ gcd++; });
            [self performSelectorOnMainThread:@selector(tick) withObject:nil waitUntilDone:NO modes:@[ NSRunLoopCommonModes ]];
            CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, ^{
                sources++;
                [self.web evaluateJavaScript:@"document.title" completionHandler:^(id v, NSError *e) { if (v) evals++; }];
            });
            CFRunLoopWakeUp(CFRunLoopGetMain());
        }
        if ([mode isEqual:@"later-twice"]) CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, ^{ counts(@"나중에 답하는 동안"); say(@"기다리는 동안 terminate: 또 부름"); [NSApp terminate:nil]; say(@"또 부른 terminate:가 돌아옴"); });
        CFRunLoopWakeUp(CFRunLoopGetMain());
        usleep(300000);
        [self performSelectorOnMainThread:@selector(reply) withObject:nil waitUntilDone:NO modes:@[ NSRunLoopCommonModes ]];
    });
    return NSTerminateLater;
}

@implementation D
- (void)tick { performs++; }
- (void)reply {
    counts(@"나중에 답하는 동안(2.3초)");
    BOOL yes = [mode isEqual:@"later-yes"];
    say(yes ? @"답: 끝냄" : @"답: 멈춤");
    waiting = NO;
    [NSApp replyToApplicationShouldTerminate:yes];
    say(@"답하기가 돌아옴");
}
- (void)userContentController:(WKUserContentController *)c didReceiveScriptMessage:(WKScriptMessage *)m { webMessages++; }
- (void)applicationWillTerminate:(NSNotification *)n { say(@"applicationWillTerminate:"); }
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    say(@"applicationDidFinishLaunching:");
    WKWebViewConfiguration *conf = [WKWebViewConfiguration new];
    [conf.userContentController addScriptMessageHandler:self name:@"t"];
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 400, 300) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    self.web = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 400, 300) configuration:conf];
    self.window.contentView = self.web;
    [self.web loadHTMLString:@"<title>잼</title><script>setInterval(()=>webkit.messageHandlers.t.postMessage(1),50)</script>" baseURL:nil];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        start = NSDate.date;
        modes = [NSMutableSet new];
        mode = @(argv[2]);
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        D *d = [D new];
        app.delegate = d;
        SEL s = @selector(applicationShouldTerminate:);
        BOOL had = [d respondsToSelector:s];
        BOOL added = class_addMethod(object_getClass(d), s, (IMP)shouldTerminate, "Q@:@");
        if (!strcmp(argv[1], "reset")) { app.delegate = nil; app.delegate = d; }
        say([NSString stringWithFormat:@"앞서 있었나 %d, 더해짐 %d, 델리게이트 %@", had, added, NSStringFromClass(object_getClass(app.delegate))]);
        CFRunLoopObserverRef o = CFRunLoopObserverCreateWithHandler(NULL, kCFRunLoopBeforeWaiting, true, 0, ^(CFRunLoopObserverRef ob, CFRunLoopActivity a) {
            observers++;
            NSString *m = CFBridgingRelease(CFRunLoopCopyCurrentMode(CFRunLoopGetMain()));
            if (m) [modes addObject:m];
        });
        CFRunLoopAddObserver(CFRunLoopGetMain(), o, kCFRunLoopCommonModes);
        // 메뉴의 끝내기와 같은 길: 메뉴 → terminate:.
        if (argc > 3 && !strcmp(argv[3], "menu")) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 4 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            // GCD 일 안에서 부르면 주 큐가 막히므로 고리의 일로 부른다.
            CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopDefaultMode, ^{ say(@"terminate: 부름"); [NSApp terminate:nil]; say(@"terminate:가 돌아옴(앱이 살아 있음)"); });
        });
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (argc > 4 ? atoi(argv[4]) : 15) * NSEC_PER_SEC), dispatch_get_global_queue(0, 0), ^{ say(@"때가 지나 스스로 끝냄(살아 있었음)"); exit(3); });
        [app run];
    }
    return 0;
}
