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
    NSString *flag = argc > 1 ? @(argv[1]) : nil;
    dispatch_after(dispatch_time(0, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      __block NSOpenPanel *p = ask(@"첫 번째");
      dispatch_after(dispatch_time(0, 3 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (!p) p = ask(@"다시");
        if (p) [p beginSheetModalForWindow:w completionHandler:^(NSModalResponse r) { printf("  닫힘 %ld\n", (long)r); fflush(stdout); }];
        dispatch_after(dispatch_time(0, 6 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
          printf("  6초 뒤 보임: %s, 시트 %s\n", p.visible ? "예" : "아니오", w.attachedSheet ? "있음" : "없음"); fflush(stdout);
          if (p) [w endSheet:p returnCode:NSModalResponseCancel];
          if (!flag) exit(0);
          [NSTimer scheduledTimerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *tm) {
            if (![NSFileManager.defaultManager fileExistsAtPath:flag]) return;
            [tm invalidate];
            if (!ask(@"앱 묶음을 바꾼 뒤")) { sleep(3); ask(@"바꾼 뒤 다시"); }
            NSTask *o = [NSTask launchedTaskWithLaunchPath:@"/usr/bin/osascript" arguments:@[ @"-e", @"with timeout of 8 seconds", @"-e", @"POSIX path of (choose file with prompt \"probe\")", @"-e", @"end timeout" ]];
            dispatch_after(dispatch_time(0, 7 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ system("screencapture -x /tmp/panel-osascript.png"); [o terminate]; exit(0); });
          }];
        });
      });
    });
    [app run];
  }
}
