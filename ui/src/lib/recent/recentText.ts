// 최근 문서의 화면 글.
export const RECENT_TEXT = {
  commandName: '최근',
  commandHint: '최근에 연 문서',
  title: '최근 문서',
  empty: '최근 문서가 없습니다.',
  hidden: (n: number) => `적어 둔 문서 ${n}개를 지금 찾을 수 없습니다.`,
  off: '최근 문서를 적지 않습니다.',
  turnOff: '끄기',
  turnOn: '켜기',
  clear: '모두 빼기',
  remove: (name: string) => `${name} 목록에서 빼기`,
  close: '닫기',
  all: '모두 보기',
  note: '목록에서 빼도 문서 파일은 그대로입니다. 끄면 적어 둔 목록도 지웁니다.',
  gone: '파일을 찾을 수 없습니다. 옮겼거나 지운 것 같습니다.',
  failed: '최근 문서를 바꾸지 못했습니다.',
} as const;
