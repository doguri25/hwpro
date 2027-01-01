// 맥에서 진짜 앱을 몬다: 두벌식 입력기를 고르고, 떠 있는 앱의 창에 시스템 글쇠와 마우스를 넣고, 장면마다 창을 찍는다.
// 사용법: drive <앱 묶음 이름> <그림 폴더> <글쇠 줄>...   (drive.sh가 부른다)
// 글쇠 줄은 probe.m과 같다. 더 있는 것: 'N' = Cmd+N, 'A' = Cmd+A, 'E' = Esc, 'O' = Option+지우기, 'L' = Cmd+지우기, 'W' = Option+←, 'P' = Cmd+O, 'S' = 창 찍기, 'F' = 화면 찍기, '~' = 3초 쉬기.
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>

static void say(NSString *line) {
    printf("%s\n", line.UTF8String);
    fflush(stdout);
}
static void rest(double s) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:s]]; }

static void source(void) {
    TISInputSourceRef now = TISCopyCurrentKeyboardInputSource();
    say([NSString stringWithFormat:@"지금 입력기: %@", (__bridge NSString *)TISGetInputSourceProperty(now, kTISPropertyInputSourceID)]);
    CFRelease(now);
}
static void korean(void) {
    for (NSString *name in @[ @"com.apple.inputmethod.Korean", @"com.apple.inputmethod.Korean.2SetKorean" ]) {
        for (id one in CFBridgingRelease(TISCreateInputSourceList((__bridge CFDictionaryRef) @{(__bridge id)kTISPropertyInputSourceID : name}, true))) {
            TISEnableInputSource((__bridge TISInputSourceRef)one);
            TISSelectInputSource((__bridge TISInputSourceRef)one);
        }
        rest(0.5);
    }
    source();
}

/// 앱의 가장 큰 창: 번호와 자리.
static uint32_t window(pid_t pid, CGRect *at) {
    uint32_t best = 0;
    CGRect box = CGRectZero;
    for (NSDictionary *w in CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID))) {
        CGRect r;
        if ([w[(id)kCGWindowOwnerPID] intValue] != pid || !CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)w[(id)kCGWindowBounds], &r)) continue;
        if (r.size.width * r.size.height > box.size.width * box.size.height) box = r, best = [w[(id)kCGWindowNumber] unsignedIntValue];
    }
    *at = box;
    return best;
}

static void post(CGEventRef e) {
    CGEventPost(kCGHIDEventTap, e);
    CFRelease(e);
}
static void press(CGKeyCode code, CGEventFlags flags) {
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down);
        CGEventSetFlags(e, flags);
        post(e);
        rest(down ? 0.03 : 0.1);
    }
}
static void hold(CGKeyCode code) {
    for (int i = 0; i <= 80; i++) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, i < 80);
        CGEventSetFlags(e, 0);
        if (i > 0 && i < 80) CGEventSetIntegerValueField(e, kCGKeyboardEventAutorepeat, 1);
        post(e);
        rest(i == 0 ? 0.4 : 0.03);
    }
}
static void click(CGPoint p, BOOL right) {
    CGMouseButton b = right ? kCGMouseButtonRight : kCGMouseButtonLeft;
    post(CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, p, b));
    rest(0.2);
    post(CGEventCreateMouseEvent(NULL, right ? kCGEventRightMouseDown : kCGEventLeftMouseDown, p, b));
    rest(0.1);
    post(CGEventCreateMouseEvent(NULL, right ? kCGEventRightMouseUp : kCGEventLeftMouseUp, p, b));
    rest(0.3);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 4) return 2;
        [NSApplication sharedApplication];
        NSRunningApplication *app = nil;
        for (int i = 0; i < 100 && !app; i++, rest(0.2)) app = [NSRunningApplication runningApplicationsWithBundleIdentifier:@(argv[1])].firstObject;
        CGRect box = CGRectZero;
        for (int i = 0; i < 100 && app && !window(app.processIdentifier, &box); i++) rest(0.2);
        if (!app || box.size.width == 0) return say(@"앱의 창이 뜨지 않음"), 1;
        rest(6);
        korean();
        [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
        rest(1);
        window(app.processIdentifier, &box);
        say([NSString stringWithFormat:@"창 %@, 앞의 앱: %@, 글쇠 넣기 허락: %d", NSStringFromRect(NSRectFromCGRect(box)), NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier, CGPreflightPostEventAccess()]);
        static const char *const letters = "asdfghjklzxcvbnmqwertyuiop";
        static const CGKeyCode codes[] = {0, 1, 2, 3, 5, 4, 38, 40, 37, 6, 7, 8, 9, 11, 45, 46, 12, 13, 14, 15, 17, 16, 32, 34, 31, 35};
        CGPoint paper = CGPointMake(CGRectGetMidX(box), CGRectGetMidY(box));
        int shot = 0;
        for (int k = 3; k < argc; k++) {
            say([NSString stringWithFormat:@"글쇠 %s", argv[k]]);
            for (const char *c = argv[k]; *c; c++) {
                const char *at = strchr(letters, *c);
                if (at) press(codes[at - letters], 0);
                else if (*c == ' ') press(49, 0);
                else if (*c == '<') press(51, 0);
                else if (*c == '^') press(36, 0);
                else if (*c == 'E') press(53, 0);
                else if (*c == 'N') press(45, kCGEventFlagMaskCommand), rest(5);
                else if (*c == 'A') press(0, kCGEventFlagMaskCommand), rest(0.5);
                else if (*c == 'O') press(51, kCGEventFlagMaskAlternate), rest(0.3);
                else if (*c == 'L') press(51, kCGEventFlagMaskCommand), rest(0.3);
                else if (*c == 'W') press(123, kCGEventFlagMaskAlternate | kCGEventFlagMaskNumericPad | kCGEventFlagMaskSecondaryFn), rest(0.3);
                else if (*c == 'P') press(31, kCGEventFlagMaskCommand), rest(2.5);
                else if (*c == 'H') hold(51);
                else if (*c == '|') rest(0.8);
                else if (*c == '~') rest(3);
                else if (*c == 'M' || *c == 'C') click(paper, *c == 'M');
                else if (*c == 'S' || *c == 'F') {
                    rest(0.8);
                    uint32_t id = window(app.processIdentifier, &box);
                    NSString *file = [NSString stringWithFormat:@"%s/%02d.png", argv[2], ++shot];
                    NSTask *t = [NSTask launchedTaskWithLaunchPath:@"/usr/sbin/screencapture" arguments:*c == 'F' ? @[ @"-x", file ] : @[ @"-x", @"-o", [NSString stringWithFormat:@"-l%u", id], file ]];
                    [t waitUntilExit];
                    say([NSString stringWithFormat:@"찍음 %02d (%d)", shot, t.terminationStatus]);
                }
            }
        }
        source();
        say([NSString stringWithFormat:@"끝: 앱이 살아 있음 %d", !app.terminated]);
    }
    return 0;
}
