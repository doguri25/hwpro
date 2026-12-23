// 떠 있는 앱에 끝내기 애플 이벤트를 보내고 답을 적는다. 로그아웃·재시동 때 loginwindow가 보내는 것과 같은 모양(까닭 kAEQuitReason)을 만든다.
// 사용법: ask <프로세스 번호> [까닭 네 글자: rlgo(로그아웃) rest(재시동) shut(시스템 종료), 비우면 까닭 없음]
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>

int main(int argc, char **argv) {
    @autoreleasepool {
        NSAppleEventDescriptor *to = [NSAppleEventDescriptor descriptorWithProcessIdentifier:atoi(argv[1])];
        NSAppleEventDescriptor *e = [NSAppleEventDescriptor appleEventWithEventClass:kCoreEventClass eventID:kAEQuitApplication targetDescriptor:to returnID:kAutoGenerateReturnID transactionID:kAnyTransactionID];
        if (argc > 2) [e setAttributeDescriptor:[NSAppleEventDescriptor descriptorWithEnumCode:NSHFSTypeCodeFromFileType([NSString stringWithFormat:@"'%s'", argv[2]])] forKeyword:kAEQuitReason];
        NSDate *t = NSDate.date;
        NSError *err = nil;
        NSAppleEventDescriptor *r = [e sendEventWithOptions:NSAppleEventSendWaitForReply timeout:90 error:&err];
        NSAppleEventDescriptor *n = [r paramDescriptorForKeyword:keyErrorNumber];
        printf("끝내기 요청(까닭 %s)의 답: %.2f초, 보내기 오류 %ld, 답의 오류 번호 %s\n", argc > 2 ? argv[2] : "없음", -t.timeIntervalSinceNow, (long)err.code, n ? n.stringValue.UTF8String : "없음");
    }
    return 0;
}
