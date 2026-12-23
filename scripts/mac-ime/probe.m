// 맥 한글 입력 기록기: 웹뷰 하나에 진짜 두벌식 입력기로 글쇠를 넣고, 입력기가 부르는 것과 페이지에 오는 사건을 차례대로 적는다.
// 사용법: probe <page.html 또는 http 주소> <이름> <글쇠 줄>...   (run.sh가 부른다)
// 글쇠 줄: 영문 소문자 = 그 자리의 글쇠(두벌식), 빈칸, '<' = 지우기, '^' = Enter, 'H' = 지우기를 2초 누르고 있기, '|' = 0.8초 쉬기, 'M' = 오른쪽 누르기, 'C' = 왼쪽 누르기,
// 'O' = Option+지우기, 'L' = Cmd+지우기, 'W' = Option+←, 'B' = Cmd+←.
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

// 웹뷰가 스스로 지키지만 머리 파일에는 없는 글 입력 규약.
@interface WKWebView (Input)
- (void)insertText:(id)s replacementRange:(NSRange)r;
- (void)setMarkedText:(id)s selectedRange:(NSRange)a replacementRange:(NSRange)r;
- (void)unmarkText;
- (void)selectedRangeWithCompletionHandler:(void (^)(NSRange))h;
- (void)attributedSubstringForProposedRange:(NSRange)r completionHandler:(void (^)(NSAttributedString *, NSRange))h;
@end

static NSMutableString *out;
static void say(NSString *line) {
    [out appendFormat:@"%@\n", line];
    printf("%s\n", line.UTF8String);
    fflush(stdout);
}
static NSString *range(NSRange r) {
    return r.location == NSNotFound ? @"없음" : [NSString stringWithFormat:@"%lu+%lu", (unsigned long)r.location, (unsigned long)r.length];
}
static NSString *plain(id s) { return [s isKindOfClass:NSAttributedString.class] ? [s string] : s; }

@interface View : WKWebView
@end
@implementation View
- (void)insertText:(id)s replacementRange:(NSRange)r {
    say([NSString stringWithFormat:@"    입력기 insertText \"%@\" 바꿀 곳 %@", plain(s), range(r)]);
    [super insertText:s replacementRange:r];
}
- (void)setMarkedText:(id)s selectedRange:(NSRange)a replacementRange:(NSRange)r {
    say([NSString stringWithFormat:@"    입력기 setMarkedText \"%@\" 바꿀 곳 %@", plain(s), range(r)]);
    [super setMarkedText:s selectedRange:a replacementRange:r];
}
- (void)unmarkText {
    say(@"    입력기 unmarkText");
    [super unmarkText];
}
- (void)doCommandBySelector:(SEL)c {
    say([NSString stringWithFormat:@"    입력기 명령 %@", NSStringFromSelector(c)]);
    [super doCommandBySelector:c];
}
- (void)selectedRangeWithCompletionHandler:(void (^)(NSRange))h {
    [super selectedRangeWithCompletionHandler:^(NSRange r) {
        say([NSString stringWithFormat:@"    물음 고른 곳 → %@", range(r)]);
        h(r);
    }];
}
- (void)attributedSubstringForProposedRange:(NSRange)q completionHandler:(void (^)(NSAttributedString *, NSRange))h {
    [super attributedSubstringForProposedRange:q completionHandler:^(NSAttributedString *s, NSRange r) {
        say([NSString stringWithFormat:@"    물음 글 %@ → \"%@\" %@", range(q), s.string ?: @"(없음)", range(r)]);
        h(s, r);
    }];
}
@end

@interface Probe : NSObject <NSApplicationDelegate, WKScriptMessageHandler, WKNavigationDelegate>
@property NSWindow *window;
@property View *web;
@property NSArray<NSString *> *lines;
@property BOOL loaded;
@property BOOL system;
@end

static void pause_(double s) {
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:s];
    while (end.timeIntervalSinceNow > 0) {
        NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:end inMode:NSDefaultRunLoopMode dequeue:YES];
        if (e) [NSApp sendEvent:e];
    }
}

/// 두벌식 입력기를 켜고 고른다.
static BOOL korean(void) {
    BOOL ok = NO;
    for (NSString *name in @[ @"com.apple.inputmethod.Korean", @"com.apple.inputmethod.Korean.2SetKorean" ]) {
        NSArray *found = CFBridgingRelease(TISCreateInputSourceList((__bridge CFDictionaryRef) @{(__bridge id)kTISPropertyInputSourceID : name}, true));
        for (id one in found) {
            TISInputSourceRef s = (__bridge TISInputSourceRef)one;
            OSStatus on = TISEnableInputSource(s), pick = TISSelectInputSource(s);
            say([NSString stringWithFormat:@"입력기 %@: 켜기 %d, 고르기 %d", name, (int)on, (int)pick]);
            ok = pick == noErr;
        }
        pause_(0.5);
    }
    TISInputSourceRef now = TISCopyCurrentKeyboardInputSource();
    say([NSString stringWithFormat:@"지금 입력기: %@", (__bridge NSString *)TISGetInputSourceProperty(now, kTISPropertyInputSourceID)]);
    CFRelease(now);
    return ok;
}

@implementation Probe
- (void)userContentController:(WKUserContentController *)c didReceiveScriptMessage:(WKScriptMessage *)m {
    say([NSString stringWithFormat:@"  %@", m.body]);
}
- (void)webView:(WKWebView *)w didFinishNavigation:(WKNavigation *)n {
    self.loaded = YES;
}

- (void)key:(CGKeyCode)code {
    [self key:code with:0];
}
- (void)key:(CGKeyCode)code with:(CGEventFlags)flags {
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down);
        CGEventSetFlags(e, flags);
        if (self.system) CGEventPost(kCGHIDEventTap, e);
        else [NSApp postEvent:[NSEvent eventWithCGEvent:e] atStart:NO];
        CFRelease(e);
        pause_(down ? 0.03 : 0.12);
    }
}

- (void)hold:(CGKeyCode)code {
    for (int i = 0; i <= 60; i++) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, i < 60);
        CGEventSetFlags(e, 0);
        if (i > 0 && i < 60) CGEventSetIntegerValueField(e, kCGKeyboardEventAutorepeat, 1);
        if (self.system) CGEventPost(kCGHIDEventTap, e);
        else [NSApp postEvent:[NSEvent eventWithCGEvent:e] atStart:NO];
        CFRelease(e);
        pause_(i == 0 ? 0.4 : 0.03);
    }
}

- (void)click:(BOOL)right {
    NSPoint p = NSMakePoint(500, 400);
    NSEventType kinds[] = {right ? NSEventTypeRightMouseDown : NSEventTypeLeftMouseDown, right ? NSEventTypeRightMouseUp : NSEventTypeLeftMouseUp};
    for (int i = 0; i < 2; i++) {
        [self.window sendEvent:[NSEvent mouseEventWithType:kinds[i] location:p modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
                                              windowNumber:self.window.windowNumber context:nil eventNumber:i clickCount:1 pressure:1]];
        pause_(0.1);
    }
}

- (void)type:(NSString *)line {
    static const char *const letters = "asdfghjklzxcvbnmqwertyuiop";
    static const CGKeyCode codes[] = {0, 1, 2, 3, 5, 4, 38, 40, 37, 6, 7, 8, 9, 11, 45, 46, 12, 13, 14, 15, 17, 16, 32, 34, 31, 35};
    for (NSUInteger i = 0; i < line.length; i++) {
        unichar c = [line characterAtIndex:i];
        say([NSString stringWithFormat:@"글쇠 %C", c]);
        const char *at = c < 128 ? strchr(letters, c) : NULL;
        if (at) [self key:codes[at - letters]];
        else if (c == ' ') [self key:49];
        else if (c == '<') [self key:51];
        else if (c == '^') [self key:36];
        else if (c == 'O') [self key:51 with:kCGEventFlagMaskAlternate];
        else if (c == 'L') [self key:51 with:kCGEventFlagMaskCommand];
        else if (c == 'W') [self key:123 with:kCGEventFlagMaskAlternate | kCGEventFlagMaskNumericPad | kCGEventFlagMaskSecondaryFn];
        else if (c == 'B') [self key:123 with:kCGEventFlagMaskCommand | kCGEventFlagMaskNumericPad | kCGEventFlagMaskSecondaryFn];
        else if (c == 'H') [self hold:51];
        else if (c == '|') pause_(0.8);
        else if (c == 'M' || c == 'C') [self click:c == 'M'];
    }
    pause_(1);
}

- (void)applicationDidFinishLaunching:(NSNotification *)n {
    [NSApp activateIgnoringOtherApps:YES];
    WKWebViewConfiguration *conf = [WKWebViewConfiguration new];
    [conf.userContentController addScriptMessageHandler:self name:@"probe"];
    NSString *dir = [NSProcessInfo.processInfo.arguments[1] stringByDeletingLastPathComponent];
    NSString *tap = [NSString stringWithContentsOfFile:[NSString stringWithUTF8String:getenv("PROBE_TAP") ?: ""] encoding:NSUTF8StringEncoding error:nil];
    [conf.userContentController addUserScript:[[WKUserScript alloc] initWithSource:tap ?: @"" injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(60, 60, 1200, 800) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    self.web = [[View alloc] initWithFrame:self.window.contentView.bounds configuration:conf];
    self.web.navigationDelegate = self;
    self.window.contentView = self.web;
    [self.window makeKeyAndOrderFront:nil];
    [self.window makeFirstResponder:self.web];
    pause_(1);
    BOOL ok = korean();
    self.system = getenv("PROBE_IN_PROCESS") == NULL && CGPreflightPostEventAccess();
    say([NSString stringWithFormat:@"글쇠 길: %@, 창이 앞에 있음: %d, 묶음 앱: %@", self.system ? @"시스템" : @"앱 안", self.window.isKeyWindow, NSBundle.mainBundle.bundleIdentifier ?: @"아님"]);
    for (NSString *line in self.lines) {
        NSString *page = NSProcessInfo.processInfo.arguments[1];
        self.loaded = NO;
        NSURL *url = [page hasPrefix:@"http"] ? [NSURL URLWithString:page] : [NSURL URLWithString:[@"?" stringByAppendingString:NSProcessInfo.processInfo.arguments[2]] relativeToURL:[NSURL fileURLWithPath:page]];
        if (url.isFileURL) [self.web loadFileURL:url.absoluteURL allowingReadAccessToURL:[NSURL fileURLWithPath:dir]];
        else [self.web loadRequest:[NSURLRequest requestWithURL:url]];
        while (!self.loaded) pause_(0.1);
        // 진짜 화면이면 새 문서를 만들고 편집칸에 초점이 갈 때까지 기다린다(tap.js의 `begin`).
        for (int i = 0; i < 300; i++) {
            __block int ready = -1;
            [self.web evaluateJavaScript:@"window.begin ? begin() : true" completionHandler:^(id v, NSError *e) { ready = [v boolValue]; }];
            while (ready < 0) pause_(0.05);
            if (ready) break;
            pause_(0.1);
        }
        pause_(0.7);
        say([NSString stringWithFormat:@"\n===== %@ [%@]", NSProcessInfo.processInfo.arguments[2], line]);
        [self type:line];
        __block BOOL done = NO;
        [self.web evaluateJavaScript:@"window.report ? report() : ''" completionHandler:^(id v, NSError *e) {
            say([NSString stringWithFormat:@"끝: %@", v ?: e.localizedDescription]);
            done = YES;
        }];
        while (!done) pause_(0.05);
    }
    exit(ok ? 0 : 3);
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 4) return 2;
        out = [NSMutableString new];
        Probe *p = [Probe new];
        NSArray *all = NSProcessInfo.processInfo.arguments;
        p.lines = [all subarrayWithRange:NSMakeRange(3, all.count - 3)];
        [NSApplication sharedApplication].delegate = p;
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp run];
    }
}
