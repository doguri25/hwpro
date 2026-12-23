// 떠 있는 앱의 창에서 이름에 주어진 글이 든 단추를 찾아 마우스로 누른다(맥의 손쉬운 사용 길). 없으면 1.
// 사용법: press <앱 묶음 이름> <단추 글>
#import <ApplicationServices/ApplicationServices.h>
#import <Cocoa/Cocoa.h>

static id get(AXUIElementRef e, CFStringRef name) {
    CFTypeRef v = NULL;
    return AXUIElementCopyAttributeValue(e, name, &v) == kAXErrorSuccess ? CFBridgingRelease(v) : nil;
}
static int seen = 0;
static id find(id e, NSString *text, int depth) {
    if (depth > 60 || ++seen > 5000) return nil;
    AXUIElementRef ax = (__bridge AXUIElementRef)e;
    if ([get(ax, kAXRoleAttribute) isEqual:@"AXButton"]) {
        for (id one in @[ get(ax, kAXTitleAttribute) ?: @"", get(ax, kAXDescriptionAttribute) ?: @"" ])
            if ([one isKindOfClass:NSString.class] && [one containsString:text]) return e;
    }
    for (id c in get(ax, kAXChildrenAttribute)) {
        id hit = find(c, text, depth + 1);
        if (hit) return hit;
    }
    return nil;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 3) return 2;
        [NSApplication sharedApplication];
        NSRunningApplication *app = [NSRunningApplication runningApplicationsWithBundleIdentifier:@(argv[1])].firstObject;
        printf("손쉬운 사용 허락 %d, 앱 %d\n", AXIsProcessTrusted(), app.processIdentifier);
        if (!app) return 1;
        [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
        id root = CFBridgingRelease(AXUIElementCreateApplication(app.processIdentifier));
        id hit = nil;
        for (int i = 0; i < 10 && !hit; i++, sleep(1)) seen = 0, hit = find(root, @(argv[2]), 0);
        printf("본 요소 %d\n", seen);
        if (!hit) return 1;
        CGPoint p = CGPointZero;
        CGSize s = CGSizeZero;
        AXValueGetValue((__bridge AXValueRef)get((__bridge AXUIElementRef)hit, kAXPositionAttribute), kAXValueTypeCGPoint, &p);
        AXValueGetValue((__bridge AXValueRef)get((__bridge AXUIElementRef)hit, kAXSizeAttribute), kAXValueTypeCGSize, &s);
        p = CGPointMake(p.x + s.width / 2, p.y + s.height / 2);
        printf("누름 %.0f,%.0f\n", p.x, p.y);
        CGEventType kinds[] = {kCGEventMouseMoved, kCGEventLeftMouseDown, kCGEventLeftMouseUp};
        for (int i = 0; i < 3; i++) {
            CGEventRef e = CGEventCreateMouseEvent(NULL, kinds[i], p, kCGMouseButtonLeft);
            CGEventPost(kCGHIDEventTap, e);
            CFRelease(e);
            usleep(150000);
        }
    }
    return 0;
}
