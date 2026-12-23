// 떠 있는 앱에 두벌식 입력기로 글쇠를 넣는다(사람이 치는 길). 마지막 글쇠와 Cmd+Q 사이를 띄우지 않는 것이 이 도구의 일이다.
// 사용법: keys <앱 묶음 이름> <글쇠 줄>...   (quit.sh가 부른다)
// 영문 소문자 = 그 자리의 글쇠, 빈칸, '^' = Enter, '/' = 빗금, 'E' = Esc, 'N' = Cmd+N, 'O' = Cmd+O, 'Q' = Cmd+Q, 'K' = Cmd 글쇠까지 진짜로 누르는 Cmd+Q, 'J' = Cmd+J(앱에 없는 글쇠: 메뉴까지 가서 AppKit이 서비스 메뉴를 채우게 한다), 'C' = 종이 누르기, 'B' = 아래 입력 막대 누르기,
// '|' = 0.8초 쉬기, '~' = 3초 쉬기, '+' = 이 뒤로 빠르게 치기(글쇠 사이 10ms).
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>

static double gap = 0.09;
static void rest(double s) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:s]]; }

static void korean(void) {
    for (NSString *name in @[ @"com.apple.inputmethod.Korean", @"com.apple.inputmethod.Korean.2SetKorean" ]) {
        for (id one in CFBridgingRelease(TISCreateInputSourceList((__bridge CFDictionaryRef) @{(__bridge id)kTISPropertyInputSourceID : name}, true))) {
            TISEnableInputSource((__bridge TISInputSourceRef)one);
            TISSelectInputSource((__bridge TISInputSourceRef)one);
        }
        rest(0.5);
    }
}
static CGRect window(pid_t pid) {
    CGRect box = CGRectZero;
    for (NSDictionary *w in CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID))) {
        CGRect r;
        if ([w[(id)kCGWindowOwnerPID] intValue] != pid || !CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)w[(id)kCGWindowBounds], &r)) continue;
        if (r.size.width * r.size.height > box.size.width * box.size.height) box = r;
    }
    return box;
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
        rest(down ? 0.01 : gap);
    }
}
static void hold(CGKeyCode code, bool down) {
    CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down);
    CGEventSetFlags(e, down ? kCGEventFlagMaskCommand : 0);
    post(e);
    rest(0.03);
}
static void click(CGPoint p) {
    CGEventType kinds[] = {kCGEventMouseMoved, kCGEventLeftMouseDown, kCGEventLeftMouseUp};
    for (int i = 0; i < 3; i++) post(CGEventCreateMouseEvent(NULL, kinds[i], p, kCGMouseButtonLeft)), rest(0.15);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSRunningApplication *app = nil;
        CGRect box = CGRectZero;
        for (int i = 0; i < 150 && box.size.width == 0; i++, rest(0.2)) {
            app = [NSRunningApplication runningApplicationsWithBundleIdentifier:@(argv[1])].firstObject;
            if (app) box = window(app.processIdentifier);
        }
        if (box.size.width == 0) return printf("앱의 창이 뜨지 않음\n"), 1;
        korean();
        [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
        rest(1);
        NSString *front = NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier;
        if (![front isEqual:@(argv[1])]) printf("앞의 앱이 다름: %s\n", front.UTF8String);
        static const char *const letters = "asdfghjklzxcvbnmqwertyuiop";
        static const CGKeyCode codes[] = {0, 1, 2, 3, 5, 4, 38, 40, 37, 6, 7, 8, 9, 11, 45, 46, 12, 13, 14, 15, 17, 16, 32, 34, 31, 35};
        for (int k = 2; k < argc; k++) for (const char *c = argv[k]; *c; c++) {
            const char *at = strchr(letters, *c);
            // Cmd+Q는 앞 글쇠를 떼자마자 누른다.
            if (c[1] == 'Q' || c[1] == 'K') gap = 0.01;
            if (at) press(codes[at - letters], 0);
            else if (*c == ' ') press(49, 0);
            else if (*c == '^') press(36, 0);
            else if (*c == '/') press(44, 0);
            else if (*c == 'E') press(53, 0);
            else if (*c == 'N') press(45, kCGEventFlagMaskCommand);
            else if (*c == 'O') press(31, kCGEventFlagMaskCommand);
            else if (*c == 'Q') press(12, kCGEventFlagMaskCommand);
            else if (*c == 'K') hold(55, true), press(12, kCGEventFlagMaskCommand), hold(55, false);
            else if (*c == 'J') hold(55, true), press(38, kCGEventFlagMaskCommand), hold(55, false);
            else if (*c == 'C') click(CGPointMake(CGRectGetMidX(box), CGRectGetMidY(box)));
            else if (*c == 'B') click(CGPointMake(CGRectGetMidX(box), CGRectGetMaxY(box) - 66));
            else if (*c == '|') rest(0.8);
            else if (*c == '~') rest(3);
            else if (*c == '+') gap = 0.01;
        }
    }
    return 0;
}
