// 녹음 화면(첫 바퀴 E3a)의 화면 글. 사용자 말로: 무엇이 잘못됐고 어떻게 하면 되는지.
import type { ErrorCode } from '../protocol';
import { eulReul } from '../chrome/openText';

export const REC_TEXT = {
  panelLabel: '녹음',
  /** 처음 녹음할 때 한 번만. 뒤의 두 문장은 PRD의 말 그대로다. */
  consent:
    '녹음은 이 컴퓨터에만 저장됩니다. 소리는 밖으로 보내지 않습니다. 참석자에게 녹음 사실을 알리세요. 내가 참여하지 않은 다른 사람들의 대화를 몰래 녹음하면 처벌받을 수 있습니다.',
  /** 입력 막대의 녹음 단추(이름과 도움말). 글쇠는 이 컴퓨터에 맞춰 적는다(`keysFor`). */
  barStart: '녹음 시작',
  barStop: '녹음 멈추기',
  barKeys: 'Ctrl+Alt+R',
  /** 첫 화면의 단추. */
  startNew: '녹음하며 회의록 쓰기',
  /** 첫 화면의 단추: 지난 녹음이 있을 때만 보인다. */
  pastButton: (n: number) => `지난 녹음 ${n}개`,
  recording: '녹음 중',
  stop: '멈추기',
  starting: '녹음을 시작하는 중…',
  stopping: '녹음을 저장하는 중…',
  /** 멈췄지만 남은 소리를 아직 글로 옮기는 중(늦은 줄이 이어서 온다). */
  finishing: '받아 적기를 마무리하는 중…',
  /** 줄이 하나도 없을 때: 받아 적을 준비가 됐음, 소리만 녹음하는 중(받을 모델이 없는 앱), 멈췄는데 글이 없음, 말소리가 없었음. */
  listening: '말하면 여기에 글로 나타납니다.',
  soundOnly: '소리만 녹음하고 있습니다.',
  noText: '아직 글로 받아 적지 않은 녹음입니다.',
  noSpeech: '받아 적을 말이 없었습니다.',
  /** 전사 단계. */
  fromStart: '처음부터 받아 적는 중',
  behind: '밀린 말을 따라가며 받아 적는 중',
  refine: '처음부터 다시 듣고 바로잡는 중',
  sttFailed: '글로 받아 적지 못하고 있습니다. 녹음은 그대로 이어집니다.',
  sttFailedDone: '글로 받아 적지 못했습니다. 소리는 저장돼 있습니다.',
  progress: '받아 적은 만큼',
  transcribe: '글로 받아 적기',
  transcribeAgain: '다시 받아 적기',
  transcribeFailed: '글로 받아 적기를 시작하지 못했습니다. 잠시 뒤에 다시 눌러 주세요.',
  transcribeBusy: '다른 녹음을 받아 적고 있습니다. 끝난 뒤에 다시 눌러 주세요.',
  /** 마이크. */
  silent: '마이크에서 소리가 들어오지 않습니다. 마이크가 꺼져 있거나 막혀 있는지 확인해 주세요.',
  denied: '빛글이 마이크를 쓰도록 허락해 주세요.',
  openMicSettings: '설정 열기',
  micSettingsFailed: '설정을 열지 못했습니다. 시스템 설정의 개인정보 보호 및 보안에서 마이크를 허락해 주세요.',
  saved: (clock: string) => `녹음을 저장했습니다 (${clock}).`,
  copy: '글 복사',
  copied: '받아 적은 글을 복사했습니다.',
  copyFailed: '글을 복사하지 못했습니다.',
  insert: '글 넣기',
  inserted: '받아 적은 글을 문서에 넣었습니다. Ctrl+Z로 되돌릴 수 있습니다.',
  close: '닫기',
  closeKey: 'Esc',
  stillRecording: '녹음 중입니다. 멈추려면 멈추기를 누르세요.',
  linesLabel: '받아 적은 글',
  noDoc: '먼저 문서를 여세요.',
  opening: '문서가 열린 뒤에 다시 눌러 주세요.',
  startFailed: '녹음을 시작하지 못했습니다.',
  /** 명령 목록의 설명. */
  commandHint: '녹음을 시작하거나 멈추기',
  listCommandHint: '지난 녹음 열기',
  /** 지난 녹음(`/녹음목록`). */
  list: '지난 녹음',
  listMine: '이 문서의 녹음',
  listOthers: '다른 녹음',
  listLoading: '지난 녹음을 찾는 중…',
  listFailed: '지난 녹음을 읽지 못했습니다. 잠시 뒤에 다시 열어 주세요.',
  listEmpty: '아직 녹음한 것이 없습니다. 입력 막대의 마이크 단추를 누르면 바로 녹음하고, 말이 여기에 글로 남습니다.',
  listRecording: '녹음 중에는 열 수 없습니다. 멈춘 뒤에 눌러 주세요.',
  listBlocked: '떠 있는 제안을 먼저 받거나 버려 주세요.',
  noTranscript: '받아 적은 글 없음',
  withTranscript: '받아 적은 글 있음',
  hasSummary: '요약 있음',
  openFailed: '녹음을 열지 못했습니다.',
  delete: '지우기',
  deleteAsk: '소리와 받아 적은 글, 요약이 함께 지워지고 되돌릴 수 없습니다.',
  deleteSure: '정말 지우기',
  deleteCancel: '취소',
  deleted: '녹음을 지웠습니다.',
  deleteBusy: '받아 적는 중인 녹음은 지울 수 없습니다. 끝난 뒤에 지워 주세요.',
  deleteFailed: '녹음을 지우지 못했습니다.',
  startBusy: '앞 녹음을 받아 적고 있습니다. 끝난 뒤에 다시 눌러 주세요.',
  stopFailed: '녹음을 멈추지 못했습니다. 다시 눌러 주세요.',
  /** 받아 적은 줄·근거 시각을 눌러 듣기(두 번째 바퀴 H1). */
  playFailed: '소리를 틀지 못했습니다.',
  playHint: '이 줄부터 듣기. 다시 누르거나 Esc를 누르면 멈춥니다.',
  playBlocked: '녹음 중에는 들을 수 없습니다. 멈춘 뒤에 눌러 주세요.',
  /** 받아 적은 글 고치기(R3b). */
  lineHint: '이 줄부터 듣기. 두 번 누르거나 F2를 누르면 고칩니다.',
  editLabel: (clock: string) => `${clock} 줄 고치기`,
  /** 고치는 칸 아래의 글쇠 안내. */
  editKeys: 'Enter 마치기 · Esc 그만두기',
  editBusy: '받아 적기가 끝난 뒤에 고칠 수 있습니다.',
  editMoved: '그사이 글이 바뀌어 고치지 못했습니다. 다시 고쳐 주세요.',
  editFailed: '고친 글을 저장하지 못했습니다. 남은 공간을 확인하고 다시 해 주세요.',
  /** 글을 모두 지운 줄. 줄은 남겨 두어 다시 고칠 수 있다. */
  emptied: '지운 줄',
  undo: '되돌리기',
  fixUndone: '함께 바꾼 곳을 되돌렸습니다. 방금 고친 곳은 그대로입니다.',
  /** "다시 받아 적기"를 처음 눌렀을 때: 고친 글이 있으면 한 번 묻는다. */
  againLoses: '다시 받아 적으면 고친 글이 사라집니다. 그래도 하려면 한 번 더 누르세요.',
  playSource: (clock: string) => `${clock}부터 듣기`,
} as const;

/** 낱말 끝 글자에 받침이 있고 ㄹ이 아니면 "으로", 아니면 "로". */
function ro(word: string): string {
  const c = (word.codePointAt(word.length - 1) ?? 0) - 0xac00;
  return c >= 0 && c <= 11171 && c % 28 !== 0 && c % 28 !== 8 ? '으로' : '로';
}

/** 고친 낱말의 알림: 여러 곳이면 몇 곳인지도 적는다. */
export function fixText(f: { from: string; to: string; count: number }): string {
  const what = f.count > 1 ? `'${f.from}' ${f.count}곳을` : `'${f.from}'${eulReul(f.from)}`;
  return `${what} '${f.to}'${ro(f.to)} 고쳤습니다`;
}

export const REC_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  NO_MIC: '마이크를 쓸 수 없습니다. 마이크가 연결돼 있는지, 빛글에 마이크 권한이 있는지 확인해 주세요.',
  REC_BUSY: '이미 녹음 중입니다.',
};

/** 녹음을 시작하다 난 오류를 사용자 말 한 줄로. */
export function recStartErrorText(code: ErrorCode | undefined): string {
  return (code && REC_ERROR_TEXT[code]) || REC_TEXT.startFailed;
}

/** 밀리초를 `mm:ss`로(1시간이 넘으면 `h:mm:ss`). */
export function fmtClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const s = total % 60;
  const m = Math.floor(total / 60) % 60;
  const h = Math.floor(total / 3600);
  const two = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${two(m)}:${two(s)}`;
}
