// 빛 무대 재기: 웹뷰 하나에 page.html의 여러 갈래를 차례로 띄우고, 페이지가 잰 것과 화면에 보이는 색을 적고 찍는다.
// 사용법: shoot <page.html> <그림을 둘 폴더> <주소 인자>...   (run.sh가 부른다)
#import <Cocoa/Cocoa.h>
#import <Metal/Metal.h>
#import <WebKit/WebKit.h>

static void say(NSString *s) { printf("%s\n", s.UTF8String); fflush(stdout); }
static void wait_(double s) {
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:s];
    while (end.timeIntervalSinceNow > 0) {
        NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:end inMode:NSDefaultRunLoopMode dequeue:YES];
        if (e) [NSApp sendEvent:e];
    }
}
/// 그림에서 웹뷰 자리(0~1)의 색 여럿. `r`은 그림 전체를 1로 본 웹뷰의 네모(왼쪽 위가 0).
static NSString *colors(NSBitmapImageRep *b, NSRect r) {
    NSMutableString *s = [NSMutableString new];
    for (int y = 0; y < 5; y++) {
        for (int x = 0; x < 8; x++) {
            NSInteger px = (r.origin.x + r.size.width * (x + 0.5) / 8) * b.pixelsWide, py = (r.origin.y + r.size.height * (y + 0.5) / 5) * b.pixelsHigh;
            NSColor *c = [[b colorAtX:px y:py] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
            [s appendFormat:@"#%02x%02x%02x ", (int)round(c.redComponent * 255), (int)round(c.greenComponent * 255), (int)round(c.blueComponent * 255)];
        }
        [s appendString:@"\n    "];
    }
    return s;
}

@interface App : NSObject <NSApplicationDelegate, WKNavigationDelegate>
@property NSWindow *window;
@property BOOL loaded;
@end
@implementation App
- (void)webView:(WKWebView *)w didFinishNavigation:(WKNavigation *)n { self.loaded = YES; }
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)w { say(@"!! 웹 프로세스가 죽음"); }
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    NSArray<NSString *> *args = NSProcessInfo.processInfo.arguments;
    for (id<MTLDevice> d in MTLCopyAllDevices())
        say([NSString stringWithFormat:@"그래픽: %@, 저전력 %d, 하나의 메모리 %d, apple7 %d, mac2 %d, metal3 %d", d.name, d.isLowPower, d.hasUnifiedMemory, [d supportsFamily:MTLGPUFamilyApple7], [d supportsFamily:MTLGPUFamilyMac2], [d supportsFamily:MTLGPUFamilyMetal3]]);
    say([NSString stringWithFormat:@"WebKit %@, 화면 %@ 배율 %g", [NSBundle bundleForClass:WKWebView.class].infoDictionary[@"CFBundleVersion"], NSStringFromRect(NSScreen.mainScreen.frame), NSScreen.mainScreen.backingScaleFactor]);
    [NSApp activateIgnoringOtherApps:YES];
    NSRect screen = NSScreen.mainScreen.frame;
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(20, NSMaxY(screen) - 60 - 620, MIN(1000, screen.size.width - 40), 600) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    [self.window makeKeyAndOrderFront:nil];
    for (NSUInteger i = 3; i < args.count; i++) {
        // 갈래마다 새 웹뷰를 쓴다(앞 갈래의 그림이 남아 보이지 않게).
        WKWebView *web = [[WKWebView alloc] initWithFrame:self.window.contentView.bounds configuration:[WKWebViewConfiguration new]];
        web.navigationDelegate = self;
        self.window.contentView = web;
        self.window.title = args[i];
        self.loaded = NO;
        NSURL *page = [NSURL fileURLWithPath:args[1]];
        [web loadFileURL:[NSURL URLWithString:[@"?" stringByAppendingString:args[i]] relativeToURL:page].absoluteURL allowingReadAccessToURL:page.URLByDeletingLastPathComponent];
        for (int k = 0; k < 200 && !self.loaded; k++) wait_(0.1);
        wait_(getenv("GL_WAIT") ? atof(getenv("GL_WAIT")) : 5);
        say([NSString stringWithFormat:@"\n===== %@", args[i]]);
        NSMutableCharacterSet *ok = NSMutableCharacterSet.alphanumericCharacterSet;
        [ok addCharactersInString:@"-"];
        NSString *name = [[args[i] componentsSeparatedByCharactersInSet:ok.invertedSet] componentsJoinedByString:@"_"];
        NSString *shot = [args[2] stringByAppendingFormat:@"/%@.png", name];
        [[NSTask launchedTaskWithLaunchPath:@"/usr/sbin/screencapture" arguments:@[ @"-x", shot ]] waitUntilExit];
        NSBitmapImageRep *b = [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfFile:shot]];
        NSRect f = [self.window contentRectForFrameRect:self.window.frame];
        if (b) say([NSString stringWithFormat:@"화면 %@", colors(b, NSMakeRect(f.origin.x / screen.size.width, (NSMaxY(screen) - NSMaxY(f)) / screen.size.height, f.size.width / screen.size.width, f.size.height / screen.size.height))]);
        __block BOOL done = NO;
        [web takeSnapshotWithConfiguration:nil completionHandler:^(NSImage *im, NSError *e) {
            NSBitmapImageRep *s = im ? [NSBitmapImageRep imageRepWithData:im.TIFFRepresentation] : nil;
            say(s ? [NSString stringWithFormat:@"웹뷰가 찍은 것 %@", colors(s, NSMakeRect(0, 0, 1, 1))] : [NSString stringWithFormat:@"웹뷰가 찍지 못함 %@", e]);
            done = YES;
        }];
        for (int k = 0; k < 200 && !done; k++) wait_(0.05);
        done = NO;
        [web evaluateJavaScript:@"report()" completionHandler:^(id v, NSError *e) {
            say([NSString stringWithFormat:@"%@", v ?: e]);
            done = YES;
        }];
        for (int k = 0; k < 200 && !done; k++) wait_(0.05);
    }
    exit(0);
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 4) return 2;
        App *a = [App new];
        [NSApplication sharedApplication].delegate = a;
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp run];
    }
}
