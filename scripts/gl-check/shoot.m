// 빛 무대 재기: 웹뷰 하나에 page.html의 여러 갈래를 차례로 띄우고, 페이지가 잰 것과 화면에 보이는 색을 적고 찍는다.
// 사용법: shoot <page.html> <그림을 둘 폴더> <주소 인자>...   (run.sh가 부른다)
#import <Cocoa/Cocoa.h>
#import <IOSurface/IOSurface.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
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

/// 웹뷰 없이 층에 바로 올린 것 여섯: 그림, 처리기가 채운 IOSurface, Metal이 채운 IOSurface, 그것을 불투명으로, CAMetalLayer, 다시 앞의 것을 거르개로.
static IOSurfaceRef surface(void) {
    return IOSurfaceCreate((__bridge CFDictionaryRef) @{(id)kIOSurfaceWidth : @200, (id)kIOSurfaceHeight : @200, (id)kIOSurfaceBytesPerElement : @4, (id)kIOSurfacePixelFormat : @((uint32_t)'BGRA')});
}
static void clear_(id<MTLDevice> dev, id<MTLTexture> t, id<CAMetalDrawable> d) {
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor renderPassDescriptor];
    p.colorAttachments[0].texture = t;
    p.colorAttachments[0].loadAction = MTLLoadActionClear;
    p.colorAttachments[0].storeAction = MTLStoreActionStore;
    p.colorAttachments[0].clearColor = MTLClearColorMake(0.2, 0.7, 0.3, 1);
    static id<MTLCommandQueue> q;
    if (!q) q = [dev newCommandQueue];
    id<MTLCommandBuffer> b = [q commandBuffer];
    [[b renderCommandEncoderWithDescriptor:p] endEncoding];
    if (d) [b presentDrawable:d];
    [b commit];
    [b waitUntilCompleted];
    if (b.error) say([NSString stringWithFormat:@"Metal 잘못 %@", b.error]);
}
static NSView *native(NSRect f) {
    id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
    NSView *v = [[NSView alloc] initWithFrame:f];
    v.wantsLayer = YES;
    v.layer.backgroundColor = CGColorCreateSRGB(0.7, 0, 0, 1);
    for (int i = 0; i < 6; i++) {
        CALayer *l = i == 4 ? [CAMetalLayer layer] : [CALayer layer];
        l.frame = NSMakeRect(20 + i * 160, 150, 140, 300);
        [v.layer addSublayer:l];
        if (i == 0) {
            l.contents = [NSImage imageWithSize:NSMakeSize(200, 200) flipped:NO drawingHandler:^BOOL(NSRect r) { [NSColor.greenColor setFill]; NSRectFill(r); return YES; }];
        } else if (i == 4) {
            CAMetalLayer *m = (CAMetalLayer *)l;
            m.device = dev;
            m.drawableSize = NSMakeSize(200, 200);
            id<CAMetalDrawable> d = [m nextDrawable];
            say([NSString stringWithFormat:@"CAMetalLayer 그림판 %@", d ? @"얻음" : @"없음"]);
            if (d) clear_(dev, d.texture, d);
        } else {
            IOSurfaceRef s = surface();
            if (i == 1) {
                IOSurfaceLock(s, 0, NULL);
                uint8_t *p = IOSurfaceGetBaseAddress(s);
                for (size_t k = 0, n = IOSurfaceGetBytesPerRow(s) * 200; k < n; k += 4) memcpy(p + k, "\x4d\xb3\x33\xff", 4);
                IOSurfaceUnlock(s, 0, NULL);
            } else {
                MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm width:200 height:200 mipmapped:NO];
                t.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead;
                clear_(dev, [dev newTextureWithDescriptor:t iosurface:s plane:0], nil);
                IOSurfaceLock(s, kIOSurfaceLockReadOnly, NULL);
                uint8_t *p = IOSurfaceGetBaseAddress(s);
                say([NSString stringWithFormat:@"Metal이 채운 IOSurface의 첫 화소 %02x%02x%02x%02x", p[2], p[1], p[0], p[3]]);
                IOSurfaceUnlock(s, kIOSurfaceLockReadOnly, NULL);
            }
            l.contents = (__bridge id)s;
            l.opaque = i == 3;
            if (i == 5) l.opacity = 0.9;
        }
    }
    return v;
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
        if ([args[i] isEqualToString:@"native"]) {
            self.window.contentView = native(self.window.contentView.bounds);
            wait_(3);
            [[NSTask launchedTaskWithLaunchPath:@"/usr/sbin/screencapture" arguments:@[ @"-x", [args[2] stringByAppendingString:@"/native.png"] ]] waitUntilExit];
            continue;
        }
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
