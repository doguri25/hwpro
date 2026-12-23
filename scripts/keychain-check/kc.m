// 열쇠고리 실험: put은 넣고, get은 묻지 않게 해 두고 읽는다. -25308이면 보통 때는 사용자에게 물었을 것이다.
#import <Foundation/Foundation.h>
#import <Security/Security.h>
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
int main(int c, char **v) {
    const char *s = v[2], *a = "a";
    OSStatus r;
    if (!strcmp(v[1], "put")) {
        r = SecKeychainAddGenericPassword(NULL, strlen(s), s, 1, a, 5, "hello", NULL);
    } else {
        SecKeychainSetUserInteractionAllowed(false);
        UInt32 n = 0; void *p = NULL;
        r = SecKeychainFindGenericPassword(NULL, strlen(s), s, 1, a, &n, &p, NULL);
    }
    printf("판 %d %s %s -> %d\n", VERSION, v[1], s, (int)r);
    return 0;
}
