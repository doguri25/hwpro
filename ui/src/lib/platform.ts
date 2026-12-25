/** 우분투 앱의 화면(WebKitGTK)인가. 개발 때 쓰는 리눅스의 Chromium은 아니다. */
export const webkitGtk = (): boolean => /Linux/.test(navigator.platform) && !/Chrom/.test(navigator.userAgent);
