// `/설정`의 "API 키" 구역 글(첫 바퀴 D1). 키 글 자체는 어떤 문구에도 넣지 않는다.

/** 저장된 키 대신 보이는 가린 점. 점 수는 늘 같다(키 길이를 드러내지 않는다). */
export const KEY_MASK = '••••••••';

export const KEY_TEXT = {
  title: 'API 키',
  label: 'Claude API 키',
  hint: '키는 이 컴퓨터의 보안 저장소에만 둡니다.',
  placeholder: '키를 붙여 넣고 Enter',
  placeholderReplace: '바꾸려면 새 키를 붙여 넣고 Enter',
  save: '저장',
  delete: '지우기',
  saved: '저장됨',
  notSaved: '저장된 키가 없습니다.',
  loading: '확인하는 중…',
  unavailable: '이 컴퓨터의 보안 저장소를 쓸 수 없어 키를 보관할 수 없습니다.',
  empty: '키를 넣어 주세요.',
  invalid: '키 모양이 올바르지 않습니다. 줄바꿈 없이 512자까지 넣을 수 있습니다.',
  /** 저장한 뒤 맞는 키인지 묻는 동안. */
  checking: '키를 저장했습니다. 맞는 키인지 확인하고 있습니다…',
  /** 물어본 답(`secret_test`). 잔액과 한도는 보지 못하므로 "쓸 수 있습니다"라고 하지 않는다. */
  check: {
    valid: '키를 저장했습니다. 맞는 키입니다.',
    invalid: '키를 저장했지만 맞지 않는 키입니다. 다시 확인해 주세요.',
    // 까닭이 여럿이고 답의 상태로는 가를 수 없다: 작업 공간, 권한, 허용 IP, 모델, 스스로 정한 한도.
    unusable: '키를 저장했지만 지금 이 키로는 AI를 쓸 수 없습니다. Claude 콘솔에서 작업 공간 하나에 묶인 키인지, 키의 권한과 허용 IP, 사용 한도를 확인해 주세요.',
    unknown: '키를 저장했습니다. 지금은 맞는 키인지 확인하지 못했습니다.',
  },
  didDelete: '키를 지웠습니다.',
  saveFailed: '키를 저장하지 못했습니다.',
  deleteFailed: '키를 지우지 못했습니다.',
  statusFailed: '키 상태를 확인하지 못했습니다.',
  retry: '다시 확인',
} as const;

/** 첫 출시가 받는 제공자 하나. */
export const KEY_PROVIDER = 'anthropic';
