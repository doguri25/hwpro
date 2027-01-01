// 파일 창을 못 얻는 때를 잰다: +[NSOpenPanel openPanel]이 비어 오는지, 얼마나 걸리는지, 다시 부르면 되는지.
#import <Cocoa/Cocoa.h>

static NSOpenPanel *ask(NSString *what) {
  NSDate *t = [NSDate date];
  NSOpenPanel *p = [NSOpenPanel openPanel];
  printf("  %s: %s, %.2f초\n", what.UTF8String, p ? NSStringFromClass([p class]).UTF8String : "비어 있음", -t.timeIntervalSinceNow);
  fflush(stdout);
  return p;
}

int main(int argc, const char **argv) {
  @autoreleasepool {
    NSApplication *app = NSApplication.sharedApplication;
    [app setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 80, 700, 500) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    w.title = @"probe"; w.releasedWhenClosed = NO;
    [w makeKeyAndOrderFront:nil];
    [app activateIgnoringOtherApps:YES];
    // 인자가 있으면 그 파일이 생길 때까지 파일 창을 한 번도 부르지 않는다(켠 뒤 묶음이 바뀐 앱).
    NSString *flag = argc > 1 ? @(argv[1]) : nil;
    [NSTimer scheduledTimerWithTimeInterval:1 repeats:YES block:^(NSTimer *tm) {
      if (flag && ![NSFileManager.defaultManager fileExistsAtPath:flag]) return;
      [tm invalidate];
      @autoreleasepool { ask(@"첫 번째(버림)"); }
      @autoreleasepool { ask(@"바로 이어 둘째(버림)"); }
      NSSavePanel *s;
      NSDate *t = [NSDate date]; s = [NSSavePanel savePanel];
      printf("  저장 창: %s, %.2f초\n", s ? "있음" : "비어 있음", -t.timeIntervalSinceNow);
      NSOpenPanel *p = ask(@"띄울 것");
      if (p) [p beginSheetModalForWindow:w completionHandler:^(NSModalResponse r) {}];
      dispatch_after(dispatch_time(0, 5 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        printf("  5초 뒤 보임: %s\n", p.visible ? "예" : "아니오"); fflush(stdout);
        if (flag) system("screencapture -x /tmp/panel-first-after-swap.png");
        exit(0);
      });
    }];
    [app run];
  }
}
