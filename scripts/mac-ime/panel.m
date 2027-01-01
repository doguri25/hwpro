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
    // 인자: 기다릴 파일, 깨우는 법(none, wake, hold), 바뀐 뒤 기다릴 초.
    NSString *flag = @(argv[1]), *how = @(argv[2]); double wait = atof(argv[3]);
    static id held;
    dispatch_after(dispatch_time(0, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      if ([how isEqual:@"wake"]) { @autoreleasepool { ask(@"바꾸기 앞에 깨움"); } }
      if ([how isEqual:@"hold"]) { held = ask(@"바꾸기 앞에 깨워 쥐고 있음"); }
      if ([how isEqual:@"save"]) { @autoreleasepool { NSSavePanel *s = [NSSavePanel savePanel]; printf("  저장 창으로 깨움: %s\n", s ? "있음" : "비어 있음"); } }
      [NSTimer scheduledTimerWithTimeInterval:1 repeats:YES block:^(NSTimer *tm) {
        if (![NSFileManager.defaultManager fileExistsAtPath:flag]) return;
        [tm invalidate];
        dispatch_after(dispatch_time(0, (int64_t)(wait * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
          printf("  바뀐 뒤 %.0f초\n", wait);
          NSDate *t = [NSDate date]; NSSavePanel *s = [NSSavePanel savePanel];
          printf("  저장 창: %s, %.2f초\n", s ? "있음" : "비어 있음", -t.timeIntervalSinceNow);
          NSOpenPanel *p = ask(@"여는 창");
          if (p) [p beginSheetModalForWindow:w completionHandler:^(NSModalResponse r) {}];
          dispatch_after(dispatch_time(0, 4 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ printf("  4초 뒤 보임: %s\n", p.visible ? "예" : "아니오"); fflush(stdout); exit(0); });
        });
      }];
    });
    [app run];
  }
}
