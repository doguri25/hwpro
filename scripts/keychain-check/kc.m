// 열쇠고리 실험: put은 넣고, get은 묻지 않게 해 두고 읽는다. -25308이면 보통 때는 사용자에게 물었을 것이다.
#import <Foundation/Foundation.h>
#import <Security/Security.h>
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
int main(int c, char **v) {
    const char *s = v[2], *a = "a";
    OSStatus r;
    if (!strcmp(v[1], "put")) {
        r = SecKeychainAddGenericPassword(NULL, strlen(s), s, 1, a, 5, "hello", NULL);
    } else if (!strcmp(v[1], "give")) {
        // 옛 판: 읽고 → 지우고 → 새 판(v[3])의 표준 입력으로 넘긴다.
        SecKeychainSetUserInteractionAllowed(false);
        UInt32 n = 0; void *p = NULL; SecKeychainItemRef it = NULL;
        r = SecKeychainFindGenericPassword(NULL, strlen(s), s, 1, a, &n, &p, &it);
        printf("옛 판 읽기 %d", (int)r);
        if (!r) printf(", 지우기 %d\n", (int)SecKeychainItemDelete(it));
        fflush(stdout);
        char cmd[2048]; snprintf(cmd, sizeof cmd, "%s take %s", v[3], s);
        FILE *f = popen(cmd, "w"); fwrite(p, 1, n, f); r = pclose(f);
    } else if (!strcmp(v[1], "take")) {
        char b[64]; size_t n = fread(b, 1, sizeof b, stdin);
        SecKeychainSetUserInteractionAllowed(false);
        r = SecKeychainAddGenericPassword(NULL, strlen(s), s, 1, a, (UInt32)n, b, NULL);
    } else {
        SecKeychainSetUserInteractionAllowed(false);
        UInt32 n = 0; void *p = NULL;
        r = SecKeychainFindGenericPassword(NULL, strlen(s), s, 1, a, &n, &p, NULL);
    }
    printf("판 %d %s %s -> %d\n", VERSION, v[1], s, (int)r);
    return 0;
}
